use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;

fn state_dir() -> PathBuf {
    super::paths::state_dir()
}

pub fn trend_file() -> PathBuf {
    state_dir().join("trend.jsonl")
}

const MIN_INTERVAL: f64 = 3600.0;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Sample {
    pub ts: f64,
    pub score: i32,
    #[serde(default)]
    pub disk_used: u64,
    #[serde(default)]
    pub mem_used: u64,
}

pub fn record_sample(score: i32, disk_used: u64, mem_used: u64) -> bool {
    let now = chrono::Utc::now().timestamp_millis() as f64 / 1000.0;
    if trend_file().exists() {
        if let Ok(text) = fs::read_to_string(trend_file()) {
            if let Some(last_line) = text.lines().last() {
                if let Ok(last) = serde_json::from_str::<serde_json::Value>(last_line) {
                    let last_ts = last.get("ts").and_then(|v| v.as_f64()).unwrap_or(0.0);
                    if now - last_ts < MIN_INTERVAL {
                        return false;
                    }
                }
            }
        }
    }
    let _ = fs::create_dir_all(state_dir());
    let entry = Sample {
        ts: now,
        score,
        disk_used,
        mem_used,
    };
    if let Ok(line) = serde_json::to_string(&entry) {
        if let Ok(mut f) = OpenOptions::new()
            .create(true)
            .append(true)
            .open(trend_file())
        {
            let _ = writeln!(f, "{}", line);
            return true;
        }
    }
    false
}

pub fn samples(limit: usize) -> Vec<Sample> {
    let text = match fs::read_to_string(trend_file()) {
        Ok(t) => t,
        Err(_) => return Vec::new(),
    };
    let lines: Vec<&str> = text.lines().collect();
    let start = lines.len().saturating_sub(limit);
    let mut out = Vec::new();
    for ln in &lines[start..] {
        if let Ok(s) = serde_json::from_str::<Sample>(ln) {
            out.push(s);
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
            "abrek-trend-test-{}-{}-{}",
            label,
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn record_sample_is_rate_limited_to_hourly() {
        let _lock = TEST_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let tmp = temp_state("rate");
        let _guard = EnvGuard::set(&[("ABREK_STATE_DIR", tmp.to_string_lossy().to_string())]);
        assert!(samples(30).is_empty());
        assert!(record_sample(80, 1000, 2000));
        assert!(!record_sample(85, 1100, 2100));
        let s = samples(30);
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].score, 80);
        assert_eq!(s[0].disk_used, 1000);
        assert_eq!(s[0].mem_used, 2000);
        assert_eq!(trend_file(), tmp.join("trend.jsonl"));
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn samples_limit_returns_newest_entries() {
        let _lock = TEST_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let tmp = temp_state("limit");
        let _guard = EnvGuard::set(&[("ABREK_STATE_DIR", tmp.to_string_lossy().to_string())]);
        let mut content = String::new();
        for i in 0..5 {
            content.push_str(&format!(
                "{{\"ts\":{},\"score\":{},\"disk_used\":0,\"mem_used\":0}}\n",
                1000 + i,
                50 + i
            ));
        }
        content.push_str("bozuk satır\n");
        fs::write(trend_file(), content).unwrap();
        let s = samples(3);
        assert_eq!(s.len(), 2);
        assert_eq!(s[0].score, 53);
        assert_eq!(s[1].score, 54);
        let _ = fs::remove_dir_all(&tmp);
    }
}
