use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;

fn state_dir() -> PathBuf {
    super::paths::state_dir()
}

pub fn history_file() -> PathBuf {
    state_dir().join("history.jsonl")
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Entry {
    pub ts: f64,
    pub action: String,
    pub detail: String,
    pub ok: bool,
}

pub fn record(action: &str, detail: &str, ok: bool) {
    let _ = fs::create_dir_all(state_dir());
    let entry = Entry {
        ts: chrono::Utc::now().timestamp_millis() as f64 / 1000.0,
        action: action.to_string(),
        detail: detail.to_string(),
        ok,
    };
    if let Ok(line) = serde_json::to_string(&entry) {
        if let Ok(mut f) = OpenOptions::new()
            .create(true)
            .append(true)
            .open(history_file())
        {
            let _ = writeln!(f, "{}", line);
        }
    }
}

pub fn entries(limit: usize) -> Vec<Entry> {
    let text = match fs::read_to_string(history_file()) {
        Ok(t) => t,
        Err(_) => return Vec::new(),
    };
    let lines: Vec<&str> = text.lines().collect();
    let start = lines.len().saturating_sub(limit);
    let mut out = Vec::new();
    for ln in lines[start..].iter().rev() {
        if let Ok(e) = serde_json::from_str::<Entry>(ln) {
            out.push(e);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::{EnvGuard, TEST_ENV_LOCK};

    fn temp_state(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "abrek-history-test-{}-{}-{}",
            label,
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn record_and_entries_are_newest_first() {
        let _lock = TEST_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let tmp = temp_state("record");
        let _guard = EnvGuard::set(&[("ABREK_STATE_DIR", tmp.to_string_lossy().to_string())]);
        assert!(entries(10).is_empty());
        record("test_action", "detail1", true);
        record("test_action2", "detail2", false);
        let ents = entries(10);
        assert_eq!(ents.len(), 2);
        assert_eq!(ents[0].action, "test_action2");
        assert!(!ents[0].ok);
        assert_eq!(ents[0].detail, "detail2");
        assert!(ents[1].ok);
        assert!(ents[0].ts > 0.0);
        assert_eq!(history_file(), tmp.join("history.jsonl"));
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn entries_respect_limit_and_skip_corrupt_lines() {
        let _lock = TEST_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let tmp = temp_state("limit");
        let _guard = EnvGuard::set(&[("ABREK_STATE_DIR", tmp.to_string_lossy().to_string())]);
        for i in 0..10 {
            record(&format!("action_{i}"), "", true);
        }
        let ents = entries(3);
        assert_eq!(ents.len(), 3);
        assert_eq!(ents[0].action, "action_9");
        assert_eq!(ents[2].action, "action_7");

        let mut f = OpenOptions::new()
            .append(true)
            .open(history_file())
            .unwrap();
        writeln!(f, "{{bozuk json").unwrap();
        let ents = entries(2);
        assert_eq!(ents.len(), 1);
        assert_eq!(ents[0].action, "action_9");
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn missing_history_file_is_empty() {
        let _lock = TEST_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let tmp = temp_state("missing");
        let _guard = EnvGuard::set(&[(
            "ABREK_STATE_DIR",
            tmp.join("yok").to_string_lossy().to_string(),
        )]);
        assert!(entries(10).is_empty());
        let _ = fs::remove_dir_all(&tmp);
    }
}
