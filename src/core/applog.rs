use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Once;

static INIT: Once = Once::new();

fn state_dir() -> PathBuf {
    super::paths::state_dir()
}

pub fn log_path() -> PathBuf {
    state_dir().join("abrek.log")
}

pub fn configure() {
    INIT.call_once(|| {
        let _ = fs::create_dir_all(state_dir());
        // Best-effort: also init env_logger for console output.
        let _ = env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info"))
            .try_init();
        log_line("INFO", "app", "=== Abrek Optimizer başlatıldı ===");
    });
}

pub fn log_line(level: &str, name: &str, msg: &str) {
    let _ = fs::create_dir_all(state_dir());
    let ts = chrono::Local::now().format("%H:%M:%S");
    let line = format!("{} [{}] abrekoptimizer.{}: {}\n", ts, level, name, msg);
    if let Ok(mut f) = OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_path())
    {
        let _ = f.write_all(line.as_bytes());
    }
    // Keep file roughly bounded (simple rotation at ~512KB).
    if let Ok(meta) = fs::metadata(log_path()) {
        if meta.len() > 512 * 1024 {
            let bak = log_path().with_extension("log.1");
            let _ = fs::rename(log_path(), bak);
        }
    }
    match level {
        "ERROR" => log::error!("[{}] {}", name, msg),
        "WARN" => log::warn!("[{}] {}", name, msg),
        "DEBUG" => log::debug!("[{}] {}", name, msg),
        _ => log::info!("[{}] {}", name, msg),
    }
}

#[macro_export]
macro_rules! log_info {
    ($name:expr, $($arg:tt)*) => {
        $crate::core::applog::log_line("INFO", $name, &format!($($arg)*))
    };
}
#[macro_export]
macro_rules! log_warn {
    ($name:expr, $($arg:tt)*) => {
        $crate::core::applog::log_line("WARN", $name, &format!($($arg)*))
    };
}
#[macro_export]
macro_rules! log_error {
    ($name:expr, $($arg:tt)*) => {
        $crate::core::applog::log_line("ERROR", $name, &format!($($arg)*))
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::{EnvGuard, TEST_ENV_LOCK};

    #[test]
    fn log_line_appends_to_state_log() {
        let _lock = TEST_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let tmp = std::env::temp_dir().join(format!(
            "abrek-applog-test-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let _ = fs::remove_dir_all(&tmp);
        let _guard = EnvGuard::set(&[("ABREK_STATE_DIR", tmp.to_string_lossy().to_string())]);
        log_line("INFO", "test", "merhaba");
        log_line("WARN", "test", "ikinci");
        let text = fs::read_to_string(log_path()).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 2);
        assert!(
            lines[0].contains("[INFO] abrekoptimizer.test: merhaba"),
            "{}",
            lines[0]
        );
        assert!(lines[1].contains("[WARN] abrekoptimizer.test: ikinci"));
        assert!(log_path().starts_with(&tmp));
        let _ = fs::remove_dir_all(&tmp);
    }
}
