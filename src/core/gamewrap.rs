//! Steam oyun sarmalayıcısı: `abrek-optimizer --game <appid> %command%`.
//!
//! Oyun başlamadan önce:
//!   1. Mevcut durumun otomatik snapshot'ı alınır (yerel, root gerekmez).
//!   2. Oyunun katalog tanımına göre oturum-güvenli tweak'ler ve (varsa) oyunla
//!      aynı adı taşıyan kayıtlı profil uygulanır. Ayrıcalıklı işlemler tek bir
//!      pkexec/privhelper çağrısında toplanır.
//!   3. Oyun çalıştırılır ve çıkış kodu beklenir.
//!   4. Çıkışta yalnızca dokunulan kategoriler snapshot'tan geri yüklenir.
//!
//! Ayarların uygulanamaması veya geri yüklenememesi oyunu başlatmayı engellemez;
//! uyarı stderr'e ve uygulama loguna yazılır.

use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::io::{Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::process::ExitStatusExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::core::games::models::GameProfile;
use crate::core::games::{library, tweaks};
use crate::core::privops::{run_ops_sync, PrivCommand};
use crate::core::{applog, gameopt as go, history, paths, profiles as prof, snapshot};

pub type LogFn = Arc<dyn Fn(&str) + Send + Sync>;

/// Oyun başlarken uygulanabilen ve oturum sonunda geri alınabilen tweak'ler.
/// (tools/paket kurulumları, kalıcı servis kapatma veya yeniden oturum gerektiren
/// tweak'ler burada yer almaz.)
pub const SESSION_TWEAK_IDS: &[&str] = &[
    "max_map_count",
    "cpu_performance",
    "epp_performance",
    "bbr",
    "swappiness",
    "thp_madvise",
    "scx_bpfland",
    "nvidia_max_perf",
    "amd_gpu_perf",
    "kwin_tearing",
];

/// Tweak kimliği → geri yüklenecek snapshot kategorileri.
pub fn session_restore_categories(tweak_id: &str) -> Option<&'static [&'static str]> {
    match tweak_id {
        "max_map_count" => Some(&["max_map_count", "sysctl_conf"]),
        "cpu_performance" => Some(&["governor"]),
        "epp_performance" => Some(&["epp"]),
        "bbr" => Some(&["tcp", "sysctl_conf"]),
        "swappiness" => Some(&["swappiness", "sysctl_conf"]),
        "thp_madvise" => Some(&["thp"]),
        "scx_bpfland" => Some(&["scx"]),
        // oturumluk; yeniden başlatmada kendiliğinden sıfırlanır
        "nvidia_max_perf" => Some(&[]),
        "amd_gpu_perf" => Some(&["amd_gpu"]),
        "kwin_tearing" => Some(&["kwin"]),
        _ => None,
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RecoverResult {
    /// none | restored | cleared | failed
    pub status: String,
    pub snapshot: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct PendingSession {
    appid: i64,
    snapshot: String,
    #[serde(default)]
    restore_cats: Vec<String>,
    #[serde(default)]
    applied_changed: bool,
    #[serde(default)]
    ts: f64,
}

fn pending_file() -> PathBuf {
    paths::state_dir().join("pending-game-session.json")
}

/// Aynı dizinde geçici dosyaya yazıp `rename` ile atomik olarak hedefe taşır.
fn write_atomic(path: &std::path::Path, bytes: &[u8]) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| "hedef dizin bulunamadı".to_string())?;
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| "geçersiz dosya adı".to_string())?;
    let tmp = parent.join(format!(
        ".{}.{}.{}.tmp",
        file_name,
        std::process::id(),
        chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
    ));
    let result = (|| -> std::io::Result<()> {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, path)?;
        if let Ok(dir) = fs::File::open(parent) {
            let _ = dir.sync_all();
        }
        Ok(())
    })();
    if let Err(e) = result {
        let _ = fs::remove_file(&tmp);
        return Err(e.to_string());
    }
    Ok(())
}

fn write_pending_session(pending: &PendingSession) -> Result<(), String> {
    let path = pending_file();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let text = serde_json::to_string(pending).map_err(|e| e.to_string())?;
    write_atomic(&path, text.as_bytes())
}

fn default_log(msg: &str) {
    let _ = writeln!(std::io::stderr(), "[abrek-optimizer] {}", msg);
    let _ = std::io::stderr().flush();
    applog::log_line("INFO", "wrapper", msg);
}

fn fold_key(s: &str) -> String {
    // Python casefold yaklaşımı: Türkçe İ/I dahil küçük harfe indir.
    s.replace(['İ', 'I'], "i").to_lowercase()
}

// ---------------------------------------------------------------------------
// Profil ve tweak komutlarını hazırlama
// ---------------------------------------------------------------------------

/// Oyun adı/id/appid ile aynı adı taşıyan kayıtlı profili bulur.
pub fn profile_if_matches(game: Option<&GameProfile>, appid: i64) -> Option<prof::Profile> {
    let mut keys: HashSet<String> = HashSet::new();
    keys.insert(appid.to_string());
    if let Some(g) = game {
        keys.insert(fold_key(&g.name));
        keys.insert(fold_key(&g.id));
    }
    for (name, p) in prof::load_all() {
        if keys.contains(&fold_key(&name)) {
            return Some(p);
        }
    }
    None
}

/// Profilin dokunduğu snapshot kategorileri.
pub fn profile_categories(p: &prof::Profile) -> BTreeSet<String> {
    let mut cats = BTreeSet::new();
    if !p.governor.is_empty() {
        cats.insert("governor".to_string());
    }
    if !p.epp.is_empty() {
        cats.insert("epp".to_string());
    }
    if !p.power_profile.is_empty() {
        cats.insert("power_profile".to_string());
    }
    if p.swappiness.is_some() {
        cats.insert("swappiness".to_string());
        cats.insert("sysctl_conf".to_string());
    }
    if !p.thp.is_empty() {
        cats.insert("thp".to_string());
    }
    if !p.amd_gpu_level.is_empty() {
        cats.insert("amd_gpu".to_string());
    }
    if !p.x3d_mode.is_empty() {
        cats.insert("x3d".to_string());
    }
    if p.bbr {
        cats.insert("tcp".to_string());
        cats.insert("sysctl_conf".to_string());
    }
    cats
}

/// `split_commands` sonucu.
#[derive(Debug, Clone, Default)]
pub struct SplitCommands {
    pub ops: Vec<Value>,
    pub user_cmds: Vec<Vec<String>>,
    pub restore_cats: BTreeSet<String>,
}

/// Komutları (ayrıcalıklı ops, kullanıcı komutları, dokunulan kategoriler) olarak ayırır.
pub fn split_commands(commands: &[PrivCommand]) -> SplitCommands {
    let mut out = SplitCommands::default();
    let mut seen_ops: HashSet<String> = HashSet::new();
    let mut seen_user: HashSet<Vec<String>> = HashSet::new();
    let mut sysctl_persist = false;

    for cmd in commands {
        if !cmd.ops.is_empty() {
            for op in &cmd.ops {
                // serde_json::Value haritaları varsayılan olarak sıralı (BTreeMap) tutulur;
                // to_string anahtarları sıralı ve boşluksuz üretir (Python sort_keys ile eşdeğer).
                let key = serde_json::to_string(op).unwrap_or_default();
                if seen_ops.contains(&key) {
                    continue;
                }
                seen_ops.insert(key);
                out.ops.push(op.clone());
                if op.get("op").and_then(|v| v.as_str()) == Some("sysctl")
                    && op.get("persist").and_then(|v| v.as_bool()) == Some(true)
                {
                    sysctl_persist = true;
                }
            }
        } else {
            if cmd.argv.is_empty() {
                continue;
            }
            if seen_user.insert(cmd.argv.clone()) {
                out.user_cmds.push(cmd.argv.clone());
            }
        }
    }

    for op in &out.ops {
        let name = op.get("op").and_then(|v| v.as_str()).unwrap_or("");
        match name {
            "governor" => {
                out.restore_cats.insert("governor".to_string());
            }
            "epp" => {
                out.restore_cats.insert("epp".to_string());
            }
            "thp" => {
                out.restore_cats.insert("thp".to_string());
            }
            "amd_gpu_level" => {
                out.restore_cats.insert("amd_gpu".to_string());
            }
            "x3d" => {
                out.restore_cats.insert("x3d".to_string());
            }
            "sysctl" => {
                if let Some(values) = op.get("values").and_then(|v| v.as_object()) {
                    if values.contains_key("vm.swappiness") {
                        out.restore_cats.insert("swappiness".to_string());
                    }
                    if values.contains_key("vm.max_map_count") {
                        out.restore_cats.insert("max_map_count".to_string());
                    }
                    if values.contains_key("net.ipv4.tcp_congestion_control") {
                        out.restore_cats.insert("tcp".to_string());
                    }
                }
            }
            "scx_set" | "scx_stop" | "scx_restart" => {
                out.restore_cats.insert("scx".to_string());
            }
            "pipewire_rt" => {
                out.restore_cats.insert("pipewire_rt".to_string());
            }
            "zram_setup" => {
                out.restore_cats.insert("zram".to_string());
            }
            "config_restore" => match op.get("file").and_then(|v| v.as_str()) {
                Some("scx_loader") => {
                    out.restore_cats.insert("scx".to_string());
                }
                Some("zram_generator") => {
                    out.restore_cats.insert("zram".to_string());
                }
                Some("pipewire_rt") => {
                    out.restore_cats.insert("pipewire_rt".to_string());
                }
                _ => {}
            },
            "service" if op.get("unit").and_then(|v| v.as_str()) == Some("scx_loader.service") => {
                // scx_loader servis değişikliği scx kategorisiyle geri alınır
                out.restore_cats.insert("scx".to_string());
            }
            _ => {}
        }
    }
    if sysctl_persist {
        out.restore_cats.insert("sysctl_conf".to_string());
    }
    // KWin / PPD kullanıcı komutları
    for cmd in &out.user_cmds {
        let flat = cmd.join(" ");
        if flat.contains("kwriteconfig") || flat.contains("qdbus") {
            out.restore_cats.insert("kwin".to_string());
        } else if flat.contains("powerprofilesctl") {
            out.restore_cats.insert("power_profile".to_string());
        }
    }
    out
}

/// Oyun için uygulanacak komutları ve geri yüklenecek kategorileri döndürür.
pub fn build_apply_commands(
    game: Option<&GameProfile>,
    appid: i64,
    st: &go::Status,
) -> (Vec<PrivCommand>, BTreeSet<String>) {
    let mut cmds: Vec<PrivCommand> = Vec::new();
    let mut cats: BTreeSet<String> = BTreeSet::new();

    if let Some(profile) = profile_if_matches(game, appid) {
        cmds.extend(profile.commands_labeled().into_iter().map(|(_, c)| c));
        cats.extend(profile_categories(&profile));
    }

    if let Some(g) = game {
        for tw in tweaks::tweaks_for_game(g, Some(st)) {
            let Some(session_cats) = session_restore_categories(tw.id) else {
                continue;
            };
            let state = tw.state(st);
            if state != tweaks::STATE_NEEDED && state != tweaks::STATE_MANUAL {
                continue;
            }
            let tw_cmds = tw.commands(st);
            if tw_cmds.is_empty() {
                continue;
            }
            cmds.extend(tw_cmds);
            for c in session_cats {
                cats.insert((*c).to_string());
            }
        }
    }

    // Sırayı koruyarak tekilleştir.
    let mut unique: Vec<PrivCommand> = Vec::new();
    let mut seen: HashSet<Vec<String>> = HashSet::new();
    for c in cmds {
        if seen.insert(c.argv.clone()) {
            unique.push(c);
        }
    }
    let split = split_commands(&unique);
    cats.extend(split.restore_cats);
    (unique, cats)
}

// ---------------------------------------------------------------------------
// Komut çalıştırma yardımcıları
// ---------------------------------------------------------------------------

/// `(tümü başarılı, en az bir işlem uygulandı)` döner.
fn apply_ops(ops: &[Value], label: &str, log: &LogFn) -> (bool, bool) {
    if ops.is_empty() {
        return (true, false);
    }
    let res = run_ops_sync(ops, 900, true);
    let changed = res.ok
        || res
            .results
            .iter()
            .any(|r| r.get("ok").and_then(|v| v.as_bool()).unwrap_or(false));
    if !res.ok {
        let mut detail = res.error.clone();
        if detail.is_empty() {
            let failed = res
                .results
                .iter()
                .find(|r| r.get("ok").and_then(|v| v.as_bool()) != Some(true));
            detail = match failed {
                Some(r) => r
                    .get("message")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                None => format!("kod {}", res.code),
            };
        }
        log(&format!("uyarı: {} uygulanamadı: {}", label, detail));
        return (false, changed);
    }
    (true, true)
}

/// Alt süreci zaman aşımıyla çalıştırır; `(çıkış kodu, stdout, stderr)`.
fn run_command_timeout(
    argv: &[String],
    timeout: Duration,
) -> Result<(i32, String, String), String> {
    if argv.is_empty() {
        return Err("boş komut".to_string());
    }
    let mut child = Command::new(&argv[0])
        .args(&argv[1..])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;

    let stdout_handle = child.stdout.take().map(|mut pipe| {
        std::thread::spawn(move || {
            let mut buf = String::new();
            let _ = pipe.read_to_string(&mut buf);
            buf
        })
    });
    let stderr_handle = child.stderr.take().map(|mut pipe| {
        std::thread::spawn(move || {
            let mut buf = String::new();
            let _ = pipe.read_to_string(&mut buf);
            buf
        })
    });

    let start = Instant::now();
    let outcome = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Ok(None) => {
                if start.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    break Err("komut zaman aşımına uğradı".to_string());
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(e) => {
                let _ = child.kill();
                break Err(e.to_string());
            }
        }
    };
    let stdout = stdout_handle
        .and_then(|h| h.join().ok())
        .unwrap_or_default();
    let stderr = stderr_handle
        .and_then(|h| h.join().ok())
        .unwrap_or_default();
    match outcome {
        Ok(status) => Ok((status.code().unwrap_or(-1), stdout, stderr)),
        Err(e) => Err(e),
    }
}

fn cmd_prefix(argv: &[String]) -> String {
    argv.iter().take(3).cloned().collect::<Vec<_>>().join(" ")
}

/// `(tümü başarılı, en az bir komut başarıyla çalıştı)` döner.
fn run_user_cmds(cmds: &[Vec<String>], label: &str, log: &LogFn) -> (bool, bool) {
    let mut all_ok = true;
    let mut changed = false;
    for argv in cmds {
        if argv.is_empty() {
            continue;
        }
        match run_command_timeout(argv, Duration::from_secs(60)) {
            Err(e) => {
                log(&format!(
                    "uyarı: {} komutu çalıştırılamadı ({}): {}",
                    label,
                    cmd_prefix(argv),
                    e
                ));
                all_ok = false;
            }
            Ok((code, stdout, stderr)) => {
                if code != 0 {
                    let combined = format!("{}{}", stderr, stdout);
                    let trimmed = combined.trim();
                    let msg = trimmed
                        .lines()
                        .last()
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| format!("kod {}", code));
                    log(&format!(
                        "uyarı: {} komutu başarısız ({}): {}",
                        label,
                        cmd_prefix(argv),
                        msg
                    ));
                    all_ok = false;
                } else {
                    changed = true;
                }
            }
        }
    }
    (all_ok, changed)
}

// ---------------------------------------------------------------------------
// Oyun süreci ve sinyal iletimi
// ---------------------------------------------------------------------------

static CHILD_PID: AtomicI32 = AtomicI32::new(-1);

extern "C" fn forward_signal_handler(sig: libc::c_int) {
    let pid = CHILD_PID.load(Ordering::SeqCst);
    if pid > 0 {
        // kill async-signal-safe'tir.
        unsafe {
            libc::kill(pid, sig);
        }
    }
}

fn install_signal_forwarders() -> Vec<(libc::c_int, libc::sighandler_t)> {
    let mut prev = Vec::new();
    let handler = forward_signal_handler as extern "C" fn(libc::c_int) as libc::sighandler_t;
    for sig in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
        let old = unsafe { libc::signal(sig, handler) };
        prev.push((sig, old));
    }
    prev
}

fn restore_signal_forwarders(prev: &[(libc::c_int, libc::sighandler_t)]) {
    for (sig, old) in prev {
        unsafe {
            libc::signal(*sig, *old);
        }
    }
    CHILD_PID.store(-1, Ordering::SeqCst);
}

/// Oyunu çalıştırır ve çıkış kodunu döner (bulunamadı → 127, diğer hata → 1).
fn run_game_process(game_argv: &[String], log: &LogFn) -> i32 {
    let mut cmd = Command::new(&game_argv[0]);
    cmd.args(&game_argv[1..]);
    match cmd.spawn() {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            log(&format!("hata: oyun komutu bulunamadı: {}", game_argv[0]));
            127
        }
        Err(e) => {
            log(&format!("hata: oyun başlatılamadı: {}", e));
            1
        }
        Ok(mut child) => {
            CHILD_PID.store(child.id() as i32, Ordering::SeqCst);
            let prev = install_signal_forwarders();
            let waited = child.wait();
            restore_signal_forwarders(&prev);
            match waited {
                Ok(status) => status
                    .code()
                    .unwrap_or_else(|| status.signal().map(|s| -s).unwrap_or(1)),
                Err(e) => {
                    log(&format!("hata: oyun süreci beklenemedi: {}", e));
                    1
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Wrapper akışı
// ---------------------------------------------------------------------------

/// Wrapper akışı; oyunun çıkış kodunu döndürür.
pub fn run_game_wrapper(appid: i64, game_argv: &[String]) -> i32 {
    let log: LogFn = Arc::new(default_log);
    run_game_wrapper_with(appid, game_argv, log, None)
}

/// Test/log enjeksiyonu için genişletilmiş wrapper akışı.
pub fn run_game_wrapper_with(
    appid: i64,
    game_argv: &[String],
    log: LogFn,
    status: Option<&go::Status>,
) -> i32 {
    if game_argv.is_empty() {
        log("hata: oyun komutu belirtilmedi (kullanım: abrek-optimizer --game <appid> %command%)");
        return 2;
    }
    let game = library::by_appid(appid);
    if game.is_none() {
        log(&format!(
            "bilgi: Steam AppID {} katalogda yok; kayıtlı profil taranıyor.",
            appid
        ));
    }

    let owned_status;
    let st: &go::Status = match status {
        Some(s) => s,
        None => {
            owned_status = go::read_status();
            &owned_status
        }
    };

    let mut cmds: Vec<PrivCommand> = Vec::new();
    let mut restore_cats: BTreeSet<String> = BTreeSet::new();
    let mut ops: Vec<Value> = Vec::new();
    let mut user_cmds: Vec<Vec<String>> = Vec::new();

    let split = split_commands(&[]);
    let _ = split;
    // Ayarları hazırla; hata durumunda oyunu yine başlat.
    let built = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        build_apply_commands(game, appid, st)
    }));
    match built {
        Ok((c, cats)) => {
            cmds = c;
            restore_cats = cats;
            let s = split_commands(&cmds);
            ops = s.ops;
            user_cmds = s.user_cmds;
        }
        Err(_) => {
            log("uyarı: oyun ayarları hazırlanamadı");
        }
    }

    let mut snapshot: Option<snapshot::Snapshot> = None;
    if !cmds.is_empty() && !restore_cats.is_empty() {
        let label = match game {
            Some(g) => g.name.clone(),
            None => appid.to_string(),
        };
        match snapshot::capture_auto(&format!("Oyun sarmalayıcısı: {}", label)) {
            Ok(s) => snapshot = Some(s),
            Err(e) => {
                // Geri yükleme noktası olmadan oturum ayarı uygulama; oyunu yine başlat.
                log(&format!(
                    "uyarı: otomatik snapshot alınamadı: {}; oyun ayarları uygulanmadan başlatılıyor",
                    e
                ));
                cmds.clear();
                ops.clear();
                user_cmds.clear();
            }
        }
    }

    // Çökme durumunda `--recover` için bekleyen oturum işaretçisi. Kayıt
    // güvenilir biçimde yazılamazsa ayarlar uygulanmaz; oyun yine başlatılır.
    let mut pending_ok = true;
    if let Some(snap) = &snapshot {
        let pending = PendingSession {
            appid,
            snapshot: snap.name.clone(),
            restore_cats: restore_cats.iter().cloned().collect(),
            applied_changed: true,
            ts: chrono::Utc::now().timestamp() as f64,
        };
        if let Err(e) = write_pending_session(&pending) {
            pending_ok = false;
            log(&format!(
                "uyarı: kurtarma kaydı yazılamadı: {}; oyun ayarları uygulanmadan başlatılıyor",
                e
            ));
        }
    }
    if !pending_ok {
        if let Some(snap) = snapshot.take() {
            let _ = snapshot::delete_snapshot(&snap.name);
        }
        cmds.clear();
        ops.clear();
        user_cmds.clear();
        restore_cats.clear();
    }
    history::record(
        "gamewrap_start",
        &format!(
            "appid={} snapshot={}",
            appid,
            snapshot.as_ref().map(|s| s.name.as_str()).unwrap_or("")
        ),
        true,
    );

    let mut applied_changed = false;
    if !cmds.is_empty() {
        let name = match game {
            Some(g) => g.name.clone(),
            None => format!("AppID {}", appid),
        };
        log(&format!(
            "{} için {} ayrıcalıklı işlem, {} kullanıcı komutu uygulanıyor...",
            name,
            ops.len(),
            user_cmds.len()
        ));
        let (ok_user, changed_user) = run_user_cmds(&user_cmds, "oyun ayarı", &log);
        let (ok_ops, changed_ops) = apply_ops(&ops, "oyun ayarı", &log);
        applied_changed = changed_user || changed_ops;
        if !(ok_user && ok_ops) {
            log("uyarı: bazı oyun ayarları uygulanamadı; uygulananlar çıkışta geri alınacak");
        }
    }
    // Uygulama bitti; bekleyen kayıttaki `applied_changed` alanını gerçek
    // sonuçla güncelle. Yazma başarısız olursa önceki (muhafazakâr: true)
    // kayıt korunur ve kurtarma yine snapshot'ı geri yükler.
    if let Some(snap) = &snapshot {
        let updated = PendingSession {
            appid,
            snapshot: snap.name.clone(),
            restore_cats: restore_cats.iter().cloned().collect(),
            applied_changed,
            ts: chrono::Utc::now().timestamp() as f64,
        };
        if let Err(e) = write_pending_session(&updated) {
            log(&format!(
                "uyarı: kurtarma kaydı güncellenemedi ({}); önceki kayıt korunuyor",
                e
            ));
        }
    }

    let rc = run_game_process(game_argv, &log);

    let mut restore_ok = true;
    if let Some(snap) = &snapshot {
        if applied_changed && !restore_cats.is_empty() {
            let cats: Vec<&str> = restore_cats.iter().map(|s| s.as_str()).collect();
            let restore_cmds = snapshot::restore_commands(snap, Some(&cats));
            let split = split_commands(&restore_cmds);
            log("oturum ayarları geri yükleniyor...");
            let (ok_user, _) = run_user_cmds(&split.user_cmds, "geri yükleme", &log);
            let (ok_ops, _) = apply_ops(&split.ops, "geri yükleme", &log);
            if ok_user && ok_ops {
                let _ = snapshot::delete_snapshot(&snap.name);
            } else {
                restore_ok = false;
                log(&format!(
                    "uyarı: oturum ayarları tam geri yüklenemedi (snapshot korundu: {})",
                    snap.name
                ));
            }
        } else {
            // Hiçbir değişiklik uygulanmadı veya geri alınacak kategori yok: boş snapshot bırakma.
            let _ = snapshot::delete_snapshot(&snap.name);
        }
        if restore_ok {
            let _ = fs::remove_file(pending_file());
        }
    }
    history::record(
        "gamewrap_end",
        &format!(
            "appid={} restore={}",
            appid,
            if restore_ok { "ok" } else { "failed" }
        ),
        restore_ok,
    );
    rc
}

/// Yarım kalmış (çökmüş) oyun oturumunun ayarlarını snapshot'tan geri yükler.
///
/// `status`: `none` (bekleyen yok), `restored` (geri yüklendi ve snapshot silindi),
/// `cleared` (geri yükleme gerekmedi), `failed` (snapshot korundu, işaretçi duruyor).
pub fn recover_pending_session() -> RecoverResult {
    let pending = pending_file();
    if !pending.exists() {
        return RecoverResult {
            status: "none".into(),
            snapshot: String::new(),
        };
    }
    let text = match fs::read_to_string(&pending) {
        Ok(t) => t,
        Err(_) => {
            // Okunamayan kaydı silme; inceleme/kurtarma için korunur.
            return RecoverResult {
                status: "failed".into(),
                snapshot: String::new(),
            };
        }
    };
    let parsed: PendingSession = match serde_json::from_str(&text) {
        Ok(p) => p,
        Err(_) => {
            // Bozuk kaydı silme; snapshot bilgisi kaybolmasın.
            return RecoverResult {
                status: "failed".into(),
                snapshot: String::new(),
            };
        }
    };
    if parsed.snapshot.is_empty() {
        let _ = fs::remove_file(&pending);
        return RecoverResult {
            status: "cleared".into(),
            snapshot: String::new(),
        };
    }
    let snap = match snapshot::load_snapshot(&parsed.snapshot) {
        Ok(s) => s,
        Err(_) => {
            // Snapshot bulunamadı: geri yükleme yapılamaz. Bekleyen kaydı
            // silme; kullanıcı snapshot'ı geri getirebilir veya kaydı inceleyebilir.
            return RecoverResult {
                status: "failed".into(),
                snapshot: parsed.snapshot,
            };
        }
    };

    let log: LogFn = Arc::new(default_log);
    let cats: Vec<&str> = parsed.restore_cats.iter().map(|s| s.as_str()).collect();
    let include = if cats.is_empty() {
        None
    } else {
        Some(cats.as_slice())
    };
    let cmds = snapshot::restore_commands(&snap, include);
    let split = split_commands(&cmds);
    log("yarım kalan oyun oturumu ayarları geri yükleniyor...");
    let (ok_user, _) = run_user_cmds(&split.user_cmds, "geri yükleme", &log);
    let (ok_ops, _) = apply_ops(&split.ops, "geri yükleme", &log);
    if ok_user && ok_ops {
        let _ = snapshot::delete_snapshot(&snap.name);
        let _ = fs::remove_file(&pending);
        RecoverResult {
            status: "restored".into(),
            snapshot: snap.name,
        }
    } else {
        // Snapshot ve işaretçi korunur; kullanıcı yeniden deneyebilir.
        RecoverResult {
            status: "failed".into(),
            snapshot: snap.name,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::gameopt::cmd_set_governor;
    use crate::core::paths::{EnvGuard, TEST_ENV_LOCK};

    fn temp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "abrek-wrap-test-{}-{}-{}",
            label,
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn session_restore_categories_match_python() {
        assert_eq!(
            session_restore_categories("max_map_count"),
            Some(&["max_map_count", "sysctl_conf"][..])
        );
        assert_eq!(
            session_restore_categories("cpu_performance"),
            Some(&["governor"][..])
        );
        assert_eq!(
            session_restore_categories("bbr"),
            Some(&["tcp", "sysctl_conf"][..])
        );
        assert_eq!(session_restore_categories("nvidia_max_perf"), Some(&[][..]));
        assert!(session_restore_categories("gamemode").is_none());
        assert!(session_restore_categories("proton_cachyos").is_none());
        for id in SESSION_TWEAK_IDS {
            assert!(session_restore_categories(id).is_some(), "{}", id);
        }
    }

    #[test]
    fn split_commands_separates_dedupes_and_tracks_categories() {
        let cmds = vec![
            cmd_set_governor("performance"),
            cmd_set_governor("performance"),
            PrivCommand::new(
                vec![
                    "powerprofilesctl".into(),
                    "set".into(),
                    "performance".into(),
                ],
                vec![],
            ),
            PrivCommand::new(
                vec![
                    "bash".into(),
                    "-lc".into(),
                    "kwriteconfig6 --file kwinrc --group Compositing --key AllowTearing true"
                        .into(),
                ],
                vec![],
            ),
            PrivCommand::new(
                vec![
                    "bash".into(),
                    "-lc".into(),
                    "systemctl enable --now scx_loader.service".into(),
                ],
                vec![
                    serde_json::json!({"op":"service","unit":"scx_loader.service","action":"enable"}),
                ],
            ),
            PrivCommand::new(
                vec!["bash".into(), "-lc".into(), "x".into()],
                vec![
                    serde_json::json!({"op":"sysctl","values":{"vm.swappiness":"180"},"persist":true}),
                ],
            ),
            PrivCommand::new(
                vec!["bash".into(), "-lc".into(), "y".into()],
                vec![
                    serde_json::json!({"op":"sysctl","values":{"net.ipv4.tcp_congestion_control":"bbr","net.core.default_qdisc":"fq"},"persist":false}),
                ],
            ),
            PrivCommand::new(
                vec!["bash".into(), "-lc".into(), "z".into()],
                vec![serde_json::json!({"op":"amd_gpu_level","level":"high"})],
            ),
        ];
        let split = split_commands(&cmds);
        assert_eq!(split.ops.len(), 5);
        assert_eq!(split.user_cmds.len(), 2);
        assert_eq!(split.user_cmds[0][0], "powerprofilesctl");
        for cat in [
            "governor",
            "power_profile",
            "kwin",
            "scx",
            "swappiness",
            "tcp",
            "sysctl_conf",
            "amd_gpu",
        ] {
            assert!(split.restore_cats.contains(cat), "eksik kategori: {}", cat);
        }
    }

    #[test]
    fn profile_categories_reflect_fields() {
        let mut p = prof::Profile::default();
        assert!(profile_categories(&p).is_empty());
        p.governor = "performance".into();
        p.epp = "performance".into();
        p.power_profile = "performance".into();
        p.swappiness = Some(180);
        p.thp = "madvise".into();
        p.amd_gpu_level = "high".into();
        p.x3d_mode = "cache".into();
        p.bbr = true;
        let cats = profile_categories(&p);
        for cat in [
            "governor",
            "epp",
            "power_profile",
            "swappiness",
            "sysctl_conf",
            "thp",
            "amd_gpu",
            "x3d",
            "tcp",
        ] {
            assert!(cats.contains(cat), "eksik: {}", cat);
        }
    }

    #[test]
    fn profile_matching_and_build_apply_commands() {
        let _lock = TEST_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp_dir("profile");
        let _guard = EnvGuard::set(&[
            (
                "ABREK_CONFIG_DIR",
                dir.join("config").to_string_lossy().to_string(),
            ),
            (
                "ABREK_STATE_DIR",
                dir.join("state").to_string_lossy().to_string(),
            ),
        ]);
        // CS2 profili oyun adıyla eşleşmeli
        let mut profiles = std::collections::BTreeMap::new();
        profiles.insert(
            "Counter-Strike 2".to_string(),
            prof::Profile {
                name: "Counter-Strike 2".into(),
                governor: "performance".into(),
                swappiness: Some(180),
                bbr: true,
                ..Default::default()
            },
        );
        prof::save_all(&profiles).unwrap();

        let cs2 = library::by_id("cs2").unwrap();
        let matched = profile_if_matches(Some(cs2), cs2.steam_appid).unwrap();
        assert_eq!(matched.governor, "performance");
        // Python davranışı: oyun adı anahtar olarak eklendiği için ad eşleşmesi yeterlidir.
        assert!(profile_if_matches(Some(cs2), 999).is_some());
        // Oyun bağlamı yoksa yalnızca appid eşleşir.
        assert!(profile_if_matches(None, 999).is_none());

        let st = go::Status {
            cpu_governor: "powersave".into(),
            tcp_cc: "cubic".into(),
            tcp_qdisc: "fq_codel".into(),
            ..Default::default()
        };
        let (cmds, cats) = build_apply_commands(Some(cs2), cs2.steam_appid, &st);
        // profil komutları + oyunun oturum tweak'leri
        assert!(cmds
            .iter()
            .any(|c| c.argv.first().map(|s| s == "sudo").unwrap_or(false)
                && c.argv.get(1).map(|s| s == "cpupower").unwrap_or(false)));
        let split = split_commands(&cmds);
        assert!(split
            .ops
            .iter()
            .any(|o| o.get("op") == Some(&Value::String("governor".into()))));
        assert!(cats.contains("governor"));
        assert!(cats.contains("sysctl_conf"));
        assert!(!cats.contains("power_profile"));
        // Sadece oturum tweak'leri: gamemode gibi araç kurulumları dahil edilmez.
        assert!(!split
            .ops
            .iter()
            .any(|o| o.get("op") == Some(&Value::String("pkg_install".into()))));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn wrapper_without_argv_returns_2() {
        let _lock = TEST_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp_dir("empty");
        let _guard = EnvGuard::set(&[("ABREK_STATE_DIR", dir.to_string_lossy().to_string())]);
        let logs: Arc<std::sync::Mutex<Vec<String>>> = Arc::new(std::sync::Mutex::new(Vec::new()));
        let logs2 = logs.clone();
        let log: LogFn = Arc::new(move |m: &str| logs2.lock().unwrap().push(m.to_string()));
        let rc = run_game_wrapper_with(730, &[], log, None);
        assert_eq!(rc, 2);
        assert!(logs
            .lock()
            .unwrap()
            .iter()
            .any(|m| m.contains("oyun komutu belirtilmedi")));
        assert!(!pending_file().exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn wrapper_runs_game_and_restores_noop_without_changes() {
        let _lock = TEST_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp_dir("noop");
        let _guard = EnvGuard::set(&[
            (
                "ABREK_STATE_DIR",
                dir.join("state").to_string_lossy().to_string(),
            ),
            (
                "ABREK_CONFIG_DIR",
                dir.join("config").to_string_lossy().to_string(),
            ),
        ]);
        // Bilinmeyen appid + kayıtlı profil yok => değişiklik yok, oyun çalışır.
        let logs: Arc<std::sync::Mutex<Vec<String>>> = Arc::new(std::sync::Mutex::new(Vec::new()));
        let logs2 = logs.clone();
        let log: LogFn = Arc::new(move |m: &str| logs2.lock().unwrap().push(m.to_string()));
        let st = go::Status {
            cpu_governor: "powersave".into(),
            ..Default::default()
        };
        let rc = run_game_wrapper_with(
            999999,
            &[
                "/bin/sh".to_string(),
                "-c".to_string(),
                "exit 7".to_string(),
            ],
            log,
            Some(&st),
        );
        assert_eq!(rc, 7);
        assert!(!pending_file().exists());
        // Değişiklik uygulanmadığı için snapshot da bırakılmamalı.
        assert!(snapshot::list_snapshots().is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn wrapper_missing_command_returns_127() {
        let _lock = TEST_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp_dir("missing");
        let _guard = EnvGuard::set(&[
            (
                "ABREK_STATE_DIR",
                dir.join("state").to_string_lossy().to_string(),
            ),
            (
                "ABREK_CONFIG_DIR",
                dir.join("config").to_string_lossy().to_string(),
            ),
        ]);
        let logs: Arc<std::sync::Mutex<Vec<String>>> = Arc::new(std::sync::Mutex::new(Vec::new()));
        let logs2 = logs.clone();
        let log: LogFn = Arc::new(move |m: &str| logs2.lock().unwrap().push(m.to_string()));
        let st = go::Status::default();
        let rc = run_game_wrapper_with(
            999999,
            &["/nonexistent-abrek-command-xyz".to_string()],
            log,
            Some(&st),
        );
        assert_eq!(rc, 127);
        assert!(logs
            .lock()
            .unwrap()
            .iter()
            .any(|m| m.contains("oyun komutu bulunamadı")));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn recover_pending_session_states() {
        let _lock = TEST_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp_dir("recover");
        let _guard = EnvGuard::set(&[("ABREK_STATE_DIR", dir.to_string_lossy().to_string())]);
        assert_eq!(recover_pending_session().status, "none");

        // snapshot olmadan pending => cleared
        fs::write(
            pending_file(),
            serde_json::to_string(&PendingSession {
                appid: 730,
                snapshot: String::new(),
                ..Default::default()
            })
            .unwrap(),
        )
        .unwrap();
        assert_eq!(recover_pending_session().status, "cleared");
        assert!(!pending_file().exists());

        // snapshot var ama geri yüklenecek komut yok => restored + snapshot silinir
        let snap = snapshot::Snapshot {
            name: "auto_test_recover".into(),
            created_at: 1_700_000_000.0,
            kwin_allow_tearing: String::new(),
            ..Default::default()
        };
        snapshot::save_snapshot(&snap).unwrap();
        fs::write(
            pending_file(),
            serde_json::to_string(&PendingSession {
                appid: 730,
                snapshot: "auto_test_recover".into(),
                restore_cats: vec!["governor".into()],
                applied_changed: true,
                ts: 1.0,
            })
            .unwrap(),
        )
        .unwrap();
        let res = recover_pending_session();
        // cpu_governor boş olduğu için sadece uygulanabilir komut yok; başarı sayılır.
        assert_eq!(res.status, "restored");
        assert_eq!(res.snapshot, "auto_test_recover");
        assert!(!pending_file().exists());
        assert!(snapshot::load_snapshot("auto_test_recover").is_err());

        // snapshot yok => failed; bekleyen kayıt incelenmek üzere korunur
        let missing = serde_json::to_string(&PendingSession {
            appid: 730,
            snapshot: "yok_boyle".into(),
            ..Default::default()
        })
        .unwrap();
        fs::write(pending_file(), &missing).unwrap();
        let res = recover_pending_session();
        assert_eq!(res.status, "failed");
        assert_eq!(res.snapshot, "yok_boyle");
        assert!(pending_file().is_file(), "bekleyen kayıt korunmalı");
        assert_eq!(fs::read_to_string(pending_file()).unwrap(), missing);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn recover_pending_session_preserves_corrupt_or_unreadable_record() {
        let _lock = TEST_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp_dir("recover-corrupt");
        let _guard = EnvGuard::set(&[("ABREK_STATE_DIR", dir.to_string_lossy().to_string())]);
        fs::create_dir_all(&dir).unwrap();

        // Bozuk JSON: kayıt silinmez, failed bildirilir.
        let corrupt = "{bozuk json";
        fs::write(pending_file(), corrupt).unwrap();
        let res = recover_pending_session();
        assert_eq!(res.status, "failed");
        assert!(res.snapshot.is_empty());
        assert!(pending_file().is_file(), "bozuk kayıt korunmalı");
        assert_eq!(fs::read_to_string(pending_file()).unwrap(), corrupt);

        // Okunamayan kayıt (dizin): silinmez, failed bildirilir.
        fs::remove_file(pending_file()).unwrap();
        fs::create_dir_all(pending_file()).unwrap();
        let res = recover_pending_session();
        assert_eq!(res.status, "failed");
        assert!(pending_file().is_dir(), "okunamayan kayıt korunmalı");
        let _ = fs::remove_dir_all(&dir);
    }

    fn save_profile_for_appid(appid: i64, governor: &str) {
        let mut profiles = std::collections::BTreeMap::new();
        profiles.insert(
            appid.to_string(),
            prof::Profile {
                name: format!("Test {}", appid),
                governor: governor.into(),
                ..Default::default()
            },
        );
        prof::save_all(&profiles).unwrap();
    }

    #[test]
    fn wrapper_pending_record_is_written_before_game_and_cleaned_after() {
        let _lock = TEST_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp_dir("pending-ok");
        let state = dir.join("state");
        fs::create_dir_all(&state).unwrap();
        let _guard = EnvGuard::set(&[
            ("ABREK_STATE_DIR", state.to_string_lossy().to_string()),
            (
                "ABREK_CONFIG_DIR",
                dir.join("config").to_string_lossy().to_string(),
            ),
            (
                "ABREK_PRIVHELPER",
                dir.join("olmayan-yardimci").to_string_lossy().to_string(),
            ),
        ]);
        save_profile_for_appid(555555, "performance");
        let captured = dir.join("captured-pending.json");
        let pending = state.join("pending-game-session.json");
        let logs: Arc<std::sync::Mutex<Vec<String>>> = Arc::new(std::sync::Mutex::new(Vec::new()));
        let logs2 = logs.clone();
        let log: LogFn = Arc::new(move |m: &str| logs2.lock().unwrap().push(m.to_string()));
        let st = go::Status {
            cpu_governor: "powersave".into(),
            ..Default::default()
        };
        let rc = run_game_wrapper_with(
            555555,
            &[
                "/bin/sh".to_string(),
                "-c".to_string(),
                "if [ -s \"$1\" ]; then cp \"$1\" \"$2\"; exit 0; else exit 9; fi".to_string(),
                "sh".to_string(),
                pending.to_string_lossy().to_string(),
                captured.to_string_lossy().to_string(),
            ],
            log,
            Some(&st),
        );
        assert_eq!(
            rc, 0,
            "oyun çalışırken bekleyen oturum kaydı yazılmış olmalı"
        );
        let copied = fs::read_to_string(&captured).unwrap();
        let pending_json: Value = serde_json::from_str(&copied).unwrap();
        assert_eq!(pending_json["appid"], 555555);
        let snap_name = pending_json["snapshot"].as_str().unwrap();
        assert!(!snap_name.is_empty());
        // Başarılı çıkışta kayıt ve snapshot temizlenir; geçici dosya kalmaz.
        assert!(!pending.exists());
        assert!(snapshot::load_snapshot(snap_name).is_err());
        let leftovers: Vec<String> = fs::read_dir(&state)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().to_string())
            .filter(|n| n.ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty(), "geçici dosyalar kaldı: {leftovers:?}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn wrapper_does_not_apply_settings_when_pending_record_cannot_be_written() {
        let _lock = TEST_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp_dir("pending-fail");
        let state = dir.join("state");
        // Kayıt yolunda dizin var: atomik yazma/rename başarısız olur.
        fs::create_dir_all(state.join("pending-game-session.json")).unwrap();
        let _guard = EnvGuard::set(&[
            ("ABREK_STATE_DIR", state.to_string_lossy().to_string()),
            (
                "ABREK_CONFIG_DIR",
                dir.join("config").to_string_lossy().to_string(),
            ),
            (
                "ABREK_PRIVHELPER",
                dir.join("olmayan-yardimci").to_string_lossy().to_string(),
            ),
        ]);
        save_profile_for_appid(555556, "performance");
        let logs: Arc<std::sync::Mutex<Vec<String>>> = Arc::new(std::sync::Mutex::new(Vec::new()));
        let logs2 = logs.clone();
        let log: LogFn = Arc::new(move |m: &str| logs2.lock().unwrap().push(m.to_string()));
        let st = go::Status {
            cpu_governor: "powersave".into(),
            ..Default::default()
        };
        let rc = run_game_wrapper_with(
            555556,
            &[
                "/bin/sh".to_string(),
                "-c".to_string(),
                "exit 0".to_string(),
            ],
            log,
            Some(&st),
        );
        assert_eq!(rc, 0, "kayıt hatasına rağmen oyun başlatılmalı");
        let logs = logs.lock().unwrap();
        assert!(
            logs.iter().any(|m| m.contains("kurtarma kaydı yazılamadı")),
            "uyarı loglanmalı: {logs:?}"
        );
        assert!(
            !logs
                .iter()
                .any(|m| m.contains("ayrıcalıklı işlem uygulanıyor")),
            "ayarlar uygulanmamalı: {logs:?}"
        );
        assert!(state.join("pending-game-session.json").is_dir());
        assert!(
            snapshot::list_snapshots().is_empty(),
            "uygulanmayan iş için snapshot bırakılmamalı"
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
