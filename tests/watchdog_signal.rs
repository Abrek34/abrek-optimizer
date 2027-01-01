//! Gözetmenin (watchdog) gerçek sinyal yolunu uçtan uca doğrulayan özel
//! (harness'sız) test ikilisi.
//!
//! `cargo test` bu dosyayı `harness = false` ile derler. Üst süreç kendisini
//! yardımcı kip ortam değişkenleriyle yeniden başlatır; yardımcı süreç tek iş
//! parçacıklı ana iş parçacığında `run_guarded_command` çalıştırır. Böylece
//! sinyal maskesi gerçek CLI kullanımındaki gibi ana iş parçacığına uygulanır
//! (libtest iş parçacığı yarışı yaşanmaz).
//!
//! Doğrulananlar (`SIGTERM`, `SIGINT`, `SIGHUP` için ayrı ayrı):
//! - çocuk süreç gerçekten sonlandırılır,
//! - geri alma tam olarak bir kez çalışır,
//! - sarmalayıcı 128+sinyal çıkış koduyla (ya da sinyalin kendisiyle) sonlanır.

#![cfg(unix)]

use std::fs;
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitCode, ExitStatus, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use abrek_optimizer::oyunmodu::watchdog::{self, RestoreOnce};

const HELPER_ENV: &str = "ABREK_WATCHDOG_HELPER";
const CHILD_PID_ENV: &str = "ABREK_WATCHDOG_CHILD_PID";
const RESTORE_LOG_ENV: &str = "ABREK_WATCHDOG_RESTORE_LOG";

fn main() -> ExitCode {
    if std::env::var(HELPER_ENV).as_deref() == Ok("1") {
        helper_mode();
        eprintln!("watchdog yardımcı kipi beklenmedik biçimde döndü");
        return ExitCode::from(99);
    }
    match run_checks() {
        Ok(()) => {
            println!("watchdog_signal: SIGTERM, SIGINT ve SIGHUP sinyal testleri geçti");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("watchdog_signal HATA: {e}");
            ExitCode::FAILURE
        }
    }
}

/// Yardımcı süreç: korumalı komutu çalıştırır; sinyal gelince süreç sinyalle
/// sonlanmalıdır. Geri alma yalnızca bir kez, dosyaya satır ekleyerek kaydedilir.
fn helper_mode() {
    let Ok(pid_path) = std::env::var(CHILD_PID_ENV) else {
        return;
    };
    let Ok(restore_log) = std::env::var(RESTORE_LOG_ENV) else {
        return;
    };
    let once = Arc::new(RestoreOnce::new());
    let log_path = PathBuf::from(restore_log);
    let restore = move || -> Result<(), String> {
        use std::io::Write;
        let mut file = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&log_path)
            .map_err(|e| e.to_string())?;
        writeln!(file, "restore").map_err(|e| e.to_string())?;
        file.sync_all().map_err(|e| e.to_string())?;
        Ok(())
    };
    let command = vec![
        "sh".to_string(),
        "-c".to_string(),
        "echo $$ > \"$1\"; exec sleep 30".to_string(),
        "sh".to_string(),
        pid_path,
    ];
    let _ = watchdog::run_guarded_command(&command, once, restore, false);
}

fn unique_temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "abrek-watchdog-signal-{}-{}-{}",
        std::process::id(),
        label,
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("geçici dizin oluşturulamadı");
    dir
}

fn wait_until(timeout: Duration, mut check: impl FnMut() -> bool) -> bool {
    let start = Instant::now();
    while start.elapsed() < timeout {
        if check() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    check()
}

fn wait_child(child: &mut Child, timeout: Duration) -> Result<ExitStatus, String> {
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status),
            Ok(None) => {
                if start.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!("yardımcı süreç {timeout:?} içinde sonlanmadı"));
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(e) => return Err(format!("yardımcı süreç durumu okunamadı: {e}")),
        }
    }
}

/// `kill(pid, 0)` süreç yoksa hata verir; zombie ise artık çalışmıyor sayılır.
fn pid_terminated(pid: i32) -> bool {
    if unsafe { libc::kill(pid, 0) } != 0 {
        return true;
    }
    match fs::read_to_string(format!("/proc/{pid}/stat")) {
        Ok(text) => text
            .rsplit_once(')')
            .and_then(|(_, rest)| rest.trim_start().chars().next())
            .is_some_and(|state| state == 'Z'),
        Err(_) => true,
    }
}

fn read_restore_count(path: &Path) -> usize {
    fs::read_to_string(path)
        .map(|text| text.lines().filter(|line| *line == "restore").count())
        .unwrap_or(0)
}

fn check_signal(sig: i32, name: &str) -> Result<(), String> {
    let dir = unique_temp_dir(name);
    let pid_path = dir.join("child.pid");
    let restore_log = dir.join("restore.log");
    let exe = std::env::current_exe().map_err(|e| format!("test ikilisi bulunamadı: {e}"))?;
    let mut child = Command::new(exe)
        .env(HELPER_ENV, "1")
        .env(CHILD_PID_ENV, &pid_path)
        .env(RESTORE_LOG_ENV, &restore_log)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("yardımcı süreç başlatılamadı: {e}"))?;
    let helper_pid = child.id() as i32;

    let result = (|| -> Result<(), String> {
        let ready = wait_until(Duration::from_secs(5), || {
            fs::read_to_string(&pid_path)
                .ok()
                .is_some_and(|t| !t.trim().is_empty())
        });
        if !ready {
            return Err(format!("{name}: çocuk süreç PID dosyası oluşmadı"));
        }
        let target_pid: i32 = fs::read_to_string(&pid_path)
            .map_err(|e| format!("{name}: PID dosyası okunamadı: {e}"))?
            .trim()
            .parse()
            .map_err(|e| format!("{name}: PID ayrıştırılamadı: {e}"))?;
        if target_pid <= 0 || target_pid == helper_pid {
            return Err(format!(
                "{name}: beklenmeyen çocuk PID ({target_pid}, yardımcı {helper_pid})"
            ));
        }

        let rc = unsafe { libc::kill(helper_pid, sig) };
        if rc != 0 {
            return Err(format!(
                "{name}: sinyal gönderilemedi: {}",
                std::io::Error::last_os_error()
            ));
        }
        let status = wait_child(&mut child, Duration::from_secs(5))?;
        // Sinyal gözetmen iş parçacığında bloklu olduğundan `raise` sonrası
        // `process::exit(128+sig)` yedek yolu çalışır; süreç sinyalle de ölebilir.
        let expected_code = 128 + sig;
        if status.signal() != Some(sig) && status.code() != Some(expected_code) {
            return Err(format!(
                "{name}: beklenen sinyal {sig} veya çıkış kodu {expected_code}, alınan durum code={:?} signal={:?}",
                status.code(),
                status.signal()
            ));
        }
        let restores = read_restore_count(&restore_log);
        if restores != 1 {
            return Err(format!(
                "{name}: geri alma {restores} kez çalıştı (tam 1 bekleniyordu)"
            ));
        }
        if !wait_until(Duration::from_secs(3), || pid_terminated(target_pid)) {
            return Err(format!(
                "{name}: çocuk süreç (PID {target_pid}) sinyalden sonra sonlanmadı"
            ));
        }
        Ok(())
    })();

    if result.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    let _ = fs::remove_dir_all(&dir);
    result
}

fn run_checks() -> Result<(), String> {
    for (sig, name) in [
        (libc::SIGTERM, "sigterm"),
        (libc::SIGINT, "sigint"),
        (libc::SIGHUP, "sighup"),
    ] {
        check_signal(sig, name)?;
    }
    Ok(())
}
