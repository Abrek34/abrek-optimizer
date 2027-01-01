//! GUI için süreç dışı oturum gözetmeni.
//!
//! GUI süreci `SIGKILL` ile öldürülürse veya çökerse, süreç içi gözetmen
//! (`watchdog.rs`) geri alma çalıştıramaz. GUI açılışta kendisini izleyen ayrı
//! bir `--session-watchdog <pid>` yardımcı süreci başlatır. Ana süreç
//! sonlandığında bu yardımcı, sahipsiz kalmış (`stale`) IRQ oturumlarını
//! kayıtlı eski değerlerine geri döndürmeyi dener.
//!
//! Geri alma root gerektirebilir; bu yüzden yardımcı süreç `privops` yolunu
//! kullanır (`pkexec` onayı istenebilir). Geri alma başarısız olursa oturum
//! etkin kalır ve elle `geri-al` ile tekrar denenebilir.

use std::process::{Command, Stdio};
use std::time::Duration;

use serde_json::Value;

use crate::core::applog;
use crate::core::privops;
use crate::oyunmodu::session::{self, Session};

const PARENT_POLL_MS: u64 = 500;
/// Normal kapanışta süreç içi geri almanın tamamlanması için kısa bekleme.
const GRACE_MS: u64 = 750;

/// Bir sahipsiz oturum için geri alma denemesi sonucu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrphanRestoreReport {
    pub session_id: String,
    pub success: bool,
    pub restored_changes: usize,
    pub error: String,
}

/// Etkin ve sahibi ölmüş (`stale`) oturumları döner.
pub fn orphan_stale_sessions() -> Result<Vec<Session>, String> {
    let sessions = session::list_sessions().map_err(|e| e.to_string())?;
    Ok(sessions
        .into_iter()
        .filter(|s| session::effective_state(s) == "stale")
        .collect())
}

/// Sahipsiz oturumların tamamını verilen yürütücüyle geri almayı dener.
/// Her oturum bağımsız denenir; biri başarısız olsa da diğerleri denenir.
pub fn restore_orphan_sessions_with<F>(mut runner: F) -> Vec<OrphanRestoreReport>
where
    F: FnMut(&[Value]) -> Result<(), String>,
{
    let sessions = match orphan_stale_sessions() {
        Ok(v) => v,
        Err(_) => return Vec::new(),
    };
    let mut reports = Vec::new();
    for s in sessions {
        let id = s.session_id.clone();
        match session::restore_session_with(&id, |ops| runner(ops)) {
            Ok(res) => reports.push(OrphanRestoreReport {
                session_id: id,
                success: true,
                restored_changes: res.restored_changes,
                error: String::new(),
            }),
            Err(e) => reports.push(OrphanRestoreReport {
                session_id: id,
                success: false,
                restored_changes: 0,
                error: e.to_string(),
            }),
        }
    }
    reports
}

fn priv_runner(ops: &[Value]) -> Result<(), String> {
    let res = privops::run_ops_sync(ops, 120, true);
    if res.ok {
        return Ok(());
    }
    if !res.error.is_empty() {
        return Err(res.error);
    }
    if let Some(idx) = res.failed_at() {
        let message = res
            .results
            .get(idx)
            .and_then(|r| r.get("message"))
            .and_then(|v| v.as_str())
            .unwrap_or("bilinmeyen hata");
        return Err(format!("işlem #{} başarısız: {message}", idx + 1));
    }
    Err(format!(
        "ayrıcalıklı yardımcı başarısız (çıkış kodu {})",
        res.code
    ))
}

/// Watcher yardımcı sürecinin ana döngüsü. `parent_pid` yaşadığı sürece
/// bekler; ana süreç öldüğünde (veya yeniden ebeveynlendirildiğinde) kısa bir
/// bekleme sonrası sahipsiz oturumları geri almayı dener.
pub fn run_parent_watchdog_process(parent_pid: u32) -> i32 {
    if parent_pid == 0 {
        return 2;
    }
    loop {
        let ppid = unsafe { libc::getppid() } as u32;
        if ppid != parent_pid || !session::is_pid_alive(parent_pid) {
            break;
        }
        std::thread::sleep(Duration::from_millis(PARENT_POLL_MS));
    }
    std::thread::sleep(Duration::from_millis(GRACE_MS));
    let reports = restore_orphan_sessions_with(priv_runner);
    for report in &reports {
        if report.success {
            let msg = format!(
                "sahipsiz oturum geri alındı: {} ({} değişiklik)",
                report.session_id, report.restored_changes
            );
            applog::log_line("INFO", "oyunmodu.supervisor", &msg);
            eprintln!("{msg}");
        } else {
            let msg = format!(
                "sahipsiz oturum geri alınamadı: {}: {}",
                report.session_id, report.error
            );
            applog::log_line("WARN", "oyunmodu.supervisor", &msg);
            eprintln!("{msg}");
        }
    }
    if reports.iter().any(|r| !r.success) {
        1
    } else {
        0
    }
}

/// Geçerli GUI sürecini izleyecek ayrı gözetmen sürecini başlatır.
/// Başarısız olursa GUI çalışmasını engellemez; hata metni döner.
pub fn spawn_watchdog_for_current_process() -> Result<(), String> {
    use std::os::unix::process::CommandExt;

    let exe = std::env::current_exe().map_err(|e| format!("gözetmen yolu bulunamadı: {e}"))?;
    let parent_pid = std::process::id();
    let mut cmd = Command::new(exe);
    cmd.arg("--session-watchdog")
        .arg(parent_pid.to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    // Terminal sinyallerinden (Ctrl-C) ve kontrol terminalinden bağımsız olsun.
    unsafe {
        cmd.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    cmd.spawn()
        .map(|_| ())
        .map_err(|e| format!("gözetmen süreci başlatılamadı: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::{EnvGuard, TEST_ENV_LOCK};
    use crate::oyunmodu::session::{SessionChange, SessionStatus};
    use std::cell::RefCell;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU32, Ordering};

    static COUNTER: AtomicU32 = AtomicU32::new(0);

    fn temp_dir(label: &str) -> PathBuf {
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "abrek-supervisor-{}-{}-{}",
            std::process::id(),
            label,
            id
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn irq_change(irq: u32, old: &str, new: &str) -> SessionChange {
        SessionChange::IrqAffinity {
            irq,
            labels: "test".into(),
            old_cpus: old.into(),
            new_cpus: new.into(),
        }
    }

    #[test]
    fn restores_only_orphaned_sessions_and_keeps_live_and_manual() {
        let _lock = TEST_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let tmp = temp_dir("orphan");
        let _env = EnvGuard::set(&[(
            "ABREK_STATE_DIR",
            tmp.join("state").to_string_lossy().to_string(),
        )]);

        let dead_pid = u32::MAX - 1; // geçersiz PID: her zaman ölü sayılır
        let dead = session::create_session(
            Some(dead_pid),
            None,
            vec![irq_change(16, "0-3", "4-7")],
            vec![],
        )
        .unwrap();
        let live = session::create_session(
            Some(std::process::id()),
            None,
            vec![irq_change(17, "0-1", "2-3")],
            vec![],
        )
        .unwrap();
        let manual =
            session::create_session(None, None, vec![irq_change(18, "0", "1")], vec![]).unwrap();

        let seen = RefCell::new(Vec::<Value>::new());
        let reports = restore_orphan_sessions_with(|ops| {
            seen.borrow_mut().extend_from_slice(ops);
            Ok(())
        });
        assert_eq!(reports.len(), 1, "yalnız sahipsiz oturum: {reports:?}");
        assert!(reports[0].success, "{reports:?}");
        assert_eq!(reports[0].session_id, dead.session_id);
        assert_eq!(reports[0].restored_changes, 1);
        let ops = seen.into_inner();
        assert_eq!(ops.len(), 1);
        assert_eq!(ops[0]["op"], "irq_affinity");
        assert_eq!(ops[0]["irq"], 16);
        assert_eq!(ops[0]["cpus"], "0-3");

        assert_eq!(
            session::load_session(&dead.session_id).unwrap().status,
            SessionStatus::Restored
        );
        assert_eq!(
            session::load_session(&live.session_id).unwrap().status,
            SessionStatus::Active
        );
        assert_eq!(
            session::load_session(&manual.session_id).unwrap().status,
            SessionStatus::Active
        );
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn failed_restore_keeps_session_active_and_can_retry() {
        let _lock = TEST_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let tmp = temp_dir("retry");
        let _env = EnvGuard::set(&[(
            "ABREK_STATE_DIR",
            tmp.join("state").to_string_lossy().to_string(),
        )]);
        let dead = session::create_session(
            Some(u32::MAX - 2),
            None,
            vec![irq_change(16, "0-3", "4-7")],
            vec![],
        )
        .unwrap();

        let reports = restore_orphan_sessions_with(|_ops| Err("izin yok".into()));
        assert_eq!(reports.len(), 1);
        assert!(!reports[0].success);
        assert!(reports[0].error.contains("izin yok"), "{:?}", reports[0]);
        let after_fail = session::load_session(&dead.session_id).unwrap();
        assert_eq!(after_fail.status, SessionStatus::Active);
        assert!(after_fail
            .notes
            .iter()
            .any(|n| n.contains("geri alma başarısız")));

        // İkinci denemede başarılı geri alma oturumu kapatır.
        let reports = restore_orphan_sessions_with(|_ops| Ok(()));
        assert_eq!(reports.len(), 1);
        assert!(reports[0].success);
        assert_eq!(
            session::load_session(&dead.session_id).unwrap().status,
            SessionStatus::Restored
        );
        // Artık sahipsiz oturum kalmadı.
        assert!(orphan_stale_sessions().unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
