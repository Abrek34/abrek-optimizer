use std::fs;
use std::io::{Read, Write};
use std::os::unix::fs::MetadataExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub const HELPER_VERSION: u32 = 1;
pub const HELPER_MARKER: &str = "__ABREK_RESULT__ ";

pub const HELPER_CANDIDATES: &[&str] = &[
    "/usr/local/lib/abrek-optimizer/privhelper.py",
    "/usr/lib/abrek-optimizer/privhelper.py",
    "/usr/libexec/abrek-optimizer/privhelper.py",
];

#[derive(Debug, Clone, Default)]
pub struct PrivCommand {
    pub argv: Vec<String>,
    pub ops: Vec<serde_json::Value>,
}

impl PrivCommand {
    pub fn new(argv: Vec<String>, ops: Vec<serde_json::Value>) -> Self {
        Self { argv, ops }
    }
    pub fn has_ops(&self) -> bool {
        !self.ops.is_empty()
    }
}

pub fn command_ops(cmd: &PrivCommand) -> Vec<serde_json::Value> {
    cmd.ops.clone()
}

fn is_trusted_helper(path: &Path) -> bool {
    let st = match fs::symlink_metadata(path) {
        Ok(s) => s,
        Err(_) => return false,
    };
    if !st.is_file() {
        return false;
    }
    if st.uid() != 0 {
        return false;
    }
    let mode = st.mode();
    if mode & 0o022 != 0 {
        return false;
    }
    if mode & 0o111 == 0 {
        return false;
    }
    // Check parents
    let mut cur = match path.parent() {
        Some(p) => p.to_path_buf(),
        None => return false,
    };
    loop {
        let dst = match fs::symlink_metadata(&cur) {
            Ok(s) => s,
            Err(_) => return false,
        };
        if !dst.is_dir() {
            return false;
        }
        if dst.uid() != 0 || (dst.mode() & 0o022) != 0 {
            return false;
        }
        if !cur.pop() {
            break;
        }
        // stop at root
        if cur.as_os_str().is_empty() || cur == Path::new("/") {
            break;
        }
    }
    true
}

pub fn find_helper() -> Option<PathBuf> {
    if let Ok(override_path) = std::env::var("ABREK_PRIVHELPER") {
        let p = PathBuf::from(override_path.trim());
        if let Ok(st) = fs::metadata(&p) {
            if st.is_file() && (st.mode() & 0o111 != 0) {
                return Some(p);
            }
        }
        return None;
    }
    for cand in HELPER_CANDIDATES {
        let p = Path::new(cand);
        if is_trusted_helper(p) {
            return Some(p.to_path_buf());
        }
    }
    None
}

pub fn pkexec_path() -> Option<String> {
    for cand in ["/usr/bin/pkexec", "/bin/pkexec", "/usr/local/bin/pkexec"] {
        if let Ok(st) = fs::metadata(cand) {
            if st.is_file() && st.uid() == 0 && (st.mode() & 0o022) == 0 && (st.mode() & 0o111) != 0
            {
                return Some(cand.to_string());
            }
        }
    }
    None
}

pub fn build_request(ops: &[serde_json::Value], stop_on_error: bool) -> String {
    let req = serde_json::json!({
        "version": HELPER_VERSION,
        "ops": ops,
        "stop_on_error": stop_on_error,
    });
    serde_json::to_string(&req).unwrap_or_else(|_| "{}".into())
}

pub fn parse_result(output: &str) -> Option<serde_json::Value> {
    for line in output.lines().rev() {
        if let Some(raw) = line.strip_prefix(HELPER_MARKER) {
            let raw = raw.trim();
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(raw) {
                if v.is_object() {
                    return Some(v);
                }
            }
        }
    }
    None
}

#[derive(Debug, Clone, Default)]
pub struct ExecResult {
    pub ok: bool,
    pub code: i32,
    pub results: Vec<serde_json::Value>,
    pub output: String,
    pub error: String,
}

impl ExecResult {
    pub fn failed_at(&self) -> Option<usize> {
        for r in &self.results {
            if r.get("ok").and_then(|v| v.as_bool()) == Some(false) {
                return r.get("index").and_then(|v| v.as_u64()).map(|x| x as usize);
            }
        }
        None
    }
}

pub fn auth_error_message(code: i32) -> String {
    match code {
        126 => "Kimlik doğrulama iptal edildi.".into(),
        127 => "Yetkilendirme reddedildi veya yardımcı çalıştırılamadı.".into(),
        _ => format!("Yardımcı beklenmeyen bir kodla çıktı: {}", code),
    }
}

fn kill_process_group(pid: i32) {
    if pid > 0 {
        unsafe {
            libc::kill(-pid, libc::SIGKILL);
            libc::kill(pid, libc::SIGKILL);
        }
    }
}

pub fn run_ops_sync(
    ops: &[serde_json::Value],
    timeout_secs: u64,
    stop_on_error: bool,
) -> ExecResult {
    run_ops_sync_with(
        ops,
        timeout_secs,
        stop_on_error,
        find_helper(),
        pkexec_path(),
    )
}

/// `run_ops_sync` ile aynı protokol; yardımcı ve pkexec yolları dışarıdan verilir (test edilebilirlik).
pub fn run_ops_sync_with(
    ops: &[serde_json::Value],
    timeout_secs: u64,
    stop_on_error: bool,
    helper: Option<PathBuf>,
    pkexec: Option<String>,
) -> ExecResult {
    if ops.is_empty() {
        return ExecResult {
            ok: true,
            code: 0,
            ..Default::default()
        };
    }
    let helper = match helper {
        Some(h) => h,
        None => return ExecResult { code: 127, error: "Ayrıcalıklı yardımcı (privhelper) kurulu değil. Kurmak için: ./install.sh --system-only".into(), ..Default::default() },
    };
    let pkexec = match pkexec {
        Some(p) => p,
        None => {
            return ExecResult {
                code: 127,
                error: "pkexec bulunamadı (polkit kurulu değil).".into(),
                ..Default::default()
            }
        }
    };
    let req = build_request(ops, stop_on_error);
    let mut cmd = Command::new(&pkexec);
    cmd.arg(&helper)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    // Çocuğu kendi süreç grubunda başlat; zaman aşımında grupça sonlandırılır.
    unsafe {
        cmd.pre_exec(|| {
            if libc::setpgid(0, 0) != 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            return ExecResult {
                code: 127,
                error: format!("Yardımcı başlatılamadı: {}", e),
                ..Default::default()
            }
        }
    };
    let pid = child.id() as i32;
    let stdout_handle = child.stdout.take().map(|mut pipe| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = pipe.read_to_end(&mut buf);
            buf
        })
    });
    let stderr_handle = child.stderr.take().map(|mut pipe| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = pipe.read_to_end(&mut buf);
            buf
        })
    });
    // İstek yazımı da ayrı iş parçacığında: çocuk stdin'i okumazsa zaman aşımı
    // yine de işler.
    let stdin = child.stdin.take();
    let req_bytes = req.into_bytes();
    let stdin_handle = std::thread::spawn(move || {
        if let Some(mut stdin) = stdin {
            let _ = stdin.write_all(&req_bytes);
            let _ = stdin.flush();
        }
    });
    let deadline = Instant::now() + Duration::from_secs(timeout_secs);
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => {
                if Instant::now() >= deadline {
                    // Zaman aşımında yalnızca doğrudan çocuğu değil, onun süreç
                    // grubundaki tüm alt süreçleri de sonlandırıp çocuğu topla.
                    kill_process_group(pid);
                    let _ = child.kill();
                    let _ = child.wait();
                    kill_process_group(pid);
                    let _ = stdin_handle.join();
                    if let Some(h) = stdout_handle {
                        let _ = h.join();
                    }
                    if let Some(h) = stderr_handle {
                        let _ = h.join();
                    }
                    return ExecResult {
                        code: 124,
                        error: "İşlem zaman aşımına uğradı.".into(),
                        ..Default::default()
                    };
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(e) => {
                kill_process_group(pid);
                let _ = child.kill();
                let _ = child.wait();
                kill_process_group(pid);
                let _ = stdin_handle.join();
                if let Some(h) = stdout_handle {
                    let _ = h.join();
                }
                if let Some(h) = stderr_handle {
                    let _ = h.join();
                }
                return ExecResult {
                    code: 127,
                    error: format!("Yardımcı başlatılamadı: {}", e),
                    ..Default::default()
                };
            }
        }
    };
    let _ = stdin_handle.join();
    let stdout = stdout_handle
        .and_then(|h| h.join().ok())
        .unwrap_or_default();
    let stderr = stderr_handle
        .and_then(|h| h.join().ok())
        .unwrap_or_default();
    let mut output = String::from_utf8_lossy(&stdout).to_string();
    output.push_str(&String::from_utf8_lossy(&stderr));
    let parsed = parse_result(&output);
    let code = status.and_then(|s| s.code()).unwrap_or(1);
    let mut ok = code == 0;
    let mut results = Vec::new();
    let mut error = String::new();
    if let Some(p) = parsed {
        results = p
            .get("results")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        error = p
            .get("error")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        ok = p.get("ok").and_then(|v| v.as_bool()).unwrap_or(false) && code == 0;
    }
    if (code == 126 || code == 127) && results.is_empty() && error.is_empty() {
        error = auth_error_message(code);
    } else if results.is_empty() && error.is_empty() {
        error = format!("Yardımcıdan geçerli sonuç alınamadı (kod {}).", code);
    }
    ExecResult {
        ok,
        code,
        results,
        output,
        error,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::{EnvGuard, TEST_ENV_LOCK};
    use std::os::unix::fs::PermissionsExt;

    fn temp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "abrek-privops-test-{}-{}-{}",
            label,
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn make_exe(path: &Path, text: &str) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, text).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    #[test]
    fn command_carries_ops_and_helpers() {
        let cmd = PrivCommand::new(
            vec!["sudo".into(), "true".into()],
            vec![serde_json::json!({"op": "scx_stop"})],
        );
        assert!(cmd.has_ops());
        assert_eq!(command_ops(&cmd).len(), 1);
        assert_eq!(command_ops(&cmd)[0]["op"], "scx_stop");
        assert!(!PrivCommand::new(vec!["true".into()], vec![]).has_ops());
    }

    #[test]
    fn build_request_and_parse_result_roundtrip() {
        let req = build_request(&[serde_json::json!({"op": "scx_stop"})], true);
        assert!(!req.contains(": "));
        let v: serde_json::Value = serde_json::from_str(&req).unwrap();
        assert_eq!(v["version"], 1);
        assert_eq!(v["stop_on_error"], true);
        assert_eq!(v["ops"][0]["op"], "scx_stop");

        assert!(parse_result("foo").is_none());
        assert!(parse_result(&format!("{HELPER_MARKER}{{bozuk")).is_none());
        assert!(parse_result(&format!("{HELPER_MARKER}[]")).is_none());
        let out = format!(
            "a\n{} {{\"ok\":true,\"results\":[]}}\nb",
            HELPER_MARKER.trim_end()
        );
        let parsed = parse_result(&out).unwrap();
        assert_eq!(parsed["ok"], true);
        assert_eq!(parsed["results"].as_array().unwrap().len(), 0);
        // Son geçerli işaret satırı kazanır.
        let multi = format!("{HELPER_MARKER}{{\"ok\":false}}\n{HELPER_MARKER}{{\"ok\":true}}");
        assert_eq!(parse_result(&multi).unwrap()["ok"], true);
    }

    #[test]
    fn auth_error_messages() {
        assert!(auth_error_message(126).starts_with("Kimlik"));
        assert!(auth_error_message(127).contains("Yetkilendir"));
        assert!(!auth_error_message(127).contains("127"));
        assert!(auth_error_message(9).contains('9'));
    }

    #[test]
    fn failed_at_returns_first_failing_index() {
        let res = ExecResult {
            ok: false,
            code: 1,
            results: vec![
                serde_json::json!({"index": 0, "ok": true}),
                serde_json::json!({"index": 1, "ok": false}),
            ],
            ..Default::default()
        };
        assert_eq!(res.failed_at(), Some(1));
        assert_eq!(ExecResult::default().failed_at(), None);
    }

    #[test]
    fn find_helper_override_and_trust_checks() {
        let _lock = TEST_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let tmp = temp_dir("helper");
        let helper = tmp.join("privhelper.py");
        make_exe(&helper, "#!/bin/sh\n");
        let _guard = EnvGuard::set(&[("ABREK_PRIVHELPER", helper.to_string_lossy().to_string())]);
        assert_eq!(find_helper(), Some(helper.clone()));

        std::env::set_var(
            "ABREK_PRIVHELPER",
            tmp.join("yok.py").to_string_lossy().to_string(),
        );
        assert!(find_helper().is_none());

        std::env::set_var("ABREK_PRIVHELPER", "");
        let _ = find_helper();

        // Kullanıcıya ait dosya / sembolik bağlantı güvenilir root yardımcısı değildir.
        assert!(!is_trusted_helper(&helper));
        let link = tmp.join("link.py");
        std::os::unix::fs::symlink(&helper, &link).unwrap();
        assert!(!is_trusted_helper(&link));
        assert!(!is_trusted_helper(&tmp.join("yok.py")));
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn run_ops_sync_with_success_protocol() {
        let tmp = temp_dir("ok");
        let helper = tmp.join("privhelper.py");
        let capture_stdin = tmp.join("stdin.json");
        let capture_argv = tmp.join("argv.txt");
        let fake = tmp.join("fake-pkexec");
        make_exe(
            &fake,
            &format!(
                "#!/bin/sh\nprintf '%s\\n' \"$@\" > '{}'\ncat > '{}'\necho 'log satırı'\necho '{} {{\"ok\":true,\"results\":[{{\"index\":0,\"op\":\"scx_stop\",\"ok\":true,\"message\":\"tamam\"}}]}}'\necho 'uyarı' >&2\nexit 0\n",
                capture_argv.display(),
                capture_stdin.display(),
                HELPER_MARKER.trim_end()
            ),
        );
        let res = run_ops_sync_with(
            &[serde_json::json!({"op": "scx_stop"})],
            10,
            true,
            Some(helper.clone()),
            Some(fake.to_string_lossy().to_string()),
        );
        assert!(res.ok, "hata: {}", res.error);
        assert_eq!(res.code, 0);
        assert_eq!(res.failed_at(), None);
        assert_eq!(res.results[0]["op"], "scx_stop");
        assert!(res.output.contains("log satırı"));
        let argv = fs::read_to_string(&capture_argv).unwrap();
        assert!(argv.trim().ends_with(&helper.to_string_lossy().to_string()));
        let req: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&capture_stdin).unwrap()).unwrap();
        assert_eq!(req["version"], 1);
        assert_eq!(req["stop_on_error"], true);
        assert_eq!(req["ops"][0]["op"], "scx_stop");
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn run_ops_sync_with_failure_marker_and_auth_codes() {
        let tmp = temp_dir("fail");
        let make = |name: &str, body: &str| -> String {
            let p = tmp.join(name);
            make_exe(&p, &format!("#!/bin/sh\ncat >/dev/null\n{body}\n"));
            p.to_string_lossy().to_string()
        };
        let ops = [serde_json::json!({"op": "scx_stop"})];

        let fail = make(
            "fail",
            &format!(
                "echo '{} {{\"ok\":false,\"results\":[{{\"index\":0,\"ok\":false,\"message\":\"reddedildi\"}}]}}'\nexit 1",
                HELPER_MARKER.trim_end()
            ),
        );
        let res = run_ops_sync_with(&ops, 5, true, Some("/h".into()), Some(fail));
        assert!(!res.ok);
        assert_eq!(res.failed_at(), Some(0));
        assert_eq!(res.code, 1);

        let cancel = make("cancel", "exit 126");
        let res = run_ops_sync_with(&ops, 5, true, Some("/h".into()), Some(cancel));
        assert!(!res.ok);
        assert_eq!(res.code, 126);
        assert!(res.error.contains("Kimlik doğrulama"));

        let denied = make("denied", "exit 127");
        let res = run_ops_sync_with(&ops, 5, true, Some("/h".into()), Some(denied));
        assert_eq!(res.code, 127);
        assert!(res.error.contains("Yetkilendirme reddedildi"));

        let garbage = make("garbage", "echo 'sonuç yok'\nexit 2");
        let res = run_ops_sync_with(&ops, 5, true, Some("/h".into()), Some(garbage));
        assert!(!res.ok);
        assert!(res.error.contains("geçerli sonuç alınamadı"));
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn run_ops_sync_with_timeout_and_missing_components() {
        let tmp = temp_dir("timeout");
        let slow = tmp.join("slow");
        make_exe(&slow, "#!/bin/sh\ncat >/dev/null\nsleep 5\nexit 0\n");
        let ops = [serde_json::json!({"op": "scx_stop"})];
        let start = std::time::Instant::now();
        let res = run_ops_sync_with(
            &ops,
            1,
            true,
            Some("/h".into()),
            Some(slow.to_string_lossy().to_string()),
        );
        assert!(!res.ok);
        assert_eq!(res.code, 124);
        assert!(res.error.contains("zaman aşımı"));
        assert!(
            start.elapsed() < std::time::Duration::from_secs(4),
            "zaman aşımı beklenenden uzun sürdü: {:?}",
            start.elapsed()
        );

        // Zaman aşımında alt süreç de sonlandırılmalı; aksi hâlde geç yan etki yazar.
        let marker = tmp.join("gec-yan-etki");
        let lingering = tmp.join("lingering");
        make_exe(
            &lingering,
            &format!(
                "#!/bin/sh\ncat >/dev/null\n( sleep 1.5; echo gec > '{}' ) &\nsleep 5\n",
                marker.display()
            ),
        );
        let start = std::time::Instant::now();
        let res = run_ops_sync_with(
            &ops,
            1,
            true,
            Some("/h".into()),
            Some(lingering.to_string_lossy().to_string()),
        );
        assert_eq!(res.code, 124);
        std::thread::sleep(std::time::Duration::from_millis(900));
        assert!(
            !marker.exists(),
            "zaman aşımından sonra alt süreç yan etki oluşturdu"
        );
        assert!(
            start.elapsed() < std::time::Duration::from_secs(4),
            "zaman aşımı sonrası bekleme çok uzun: {:?}",
            start.elapsed()
        );

        let res = run_ops_sync_with(&ops, 5, true, None, Some("/bin/true".into()));
        assert_eq!(res.code, 127);
        assert!(res.error.contains("privhelper"));

        let res = run_ops_sync_with(&ops, 5, true, Some("/h".into()), None);
        assert_eq!(res.code, 127);
        assert!(res.error.contains("pkexec"));

        let res = run_ops_sync_with(&[], 5, true, None, None);
        assert!(res.ok);
        assert_eq!(res.code, 0);
        let _ = fs::remove_dir_all(&tmp);
    }
}
