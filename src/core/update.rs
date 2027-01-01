//! GitHub Releases tabanlı isteğe bağlı (opt-in) güncelleme denetimi.
//!
//! Varsayılan olarak kapalıdır; kullanıcı ayarlardan açana kadar hiçbir ağ
//! isteği yapılmaz. Ağ erişimi yalnızca GitHub API'sine yöneliktir.

use std::fs;
use std::io::Read;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::core::paths;

pub const GITHUB_REPO: &str = "Abrek34/abrek-optimizer";
pub const RELEASES_API: &str =
    "https://api.github.com/repos/Abrek34/abrek-optimizer/releases/latest";
pub const RELEASES_PAGE: &str = "https://github.com/Abrek34/abrek-optimizer/releases";
pub const CHECK_INTERVAL_S: f64 = 24.0 * 3600.0;
pub const SETTINGS_FILENAME: &str = "settings.json";

/// Güncelleme denetimi başarısız oldu (ağ / API hatası).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateCheckError(pub String);

impl std::fmt::Display for UpdateCheckError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl std::error::Error for UpdateCheckError {}

fn default_releases_page() -> String {
    RELEASES_PAGE.to_string()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateInfo {
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub tag: String,
    #[serde(default = "default_releases_page")]
    pub url: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub published_at: String,
}

impl Default for UpdateInfo {
    fn default() -> Self {
        Self {
            version: String::new(),
            tag: String::new(),
            url: default_releases_page(),
            name: String::new(),
            notes: String::new(),
            published_at: String::new(),
        }
    }
}

impl UpdateInfo {
    pub fn to_dict(&self) -> Value {
        serde_json::to_value(self).unwrap_or_else(|_| Value::Object(Map::new()))
    }

    pub fn from_dict(data: &Value) -> Self {
        let s = |key: &str, default: &str| -> String {
            data.get(key)
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
                .unwrap_or_else(|| default.to_string())
        };
        let url = match data.get("url").and_then(|v| v.as_str()) {
            Some(u) if !u.is_empty() => u.to_string(),
            _ => RELEASES_PAGE.to_string(),
        };
        Self {
            version: s("version", ""),
            tag: s("tag", ""),
            url,
            name: s("name", ""),
            notes: s("notes", ""),
            published_at: s("published_at", ""),
        }
    }
}

fn now_secs() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

// ---------------------------------------------------------------------------
// Ayarlar
// ---------------------------------------------------------------------------

pub fn settings_path() -> std::path::PathBuf {
    paths::config_dir().join(SETTINGS_FILENAME)
}

pub fn load_settings() -> Map<String, Value> {
    let text = match fs::read_to_string(settings_path()) {
        Ok(t) => t,
        Err(_) => return Map::new(),
    };
    match serde_json::from_str::<Value>(&text) {
        Ok(Value::Object(map)) => map,
        _ => Map::new(),
    }
}

pub fn save_settings(data: &Map<String, Value>) {
    let path = settings_path();
    let Some(parent) = path.parent() else { return };
    if fs::create_dir_all(parent).is_err() {
        return;
    }
    let tmp = path.with_extension("tmp");
    let text = match serde_json::to_string_pretty(&Value::Object(data.clone())) {
        Ok(t) => t,
        Err(_) => return,
    };
    if fs::write(&tmp, text).is_ok() {
        let _ = fs::rename(&tmp, &path);
    }
}

pub fn update_check_enabled() -> bool {
    load_settings()
        .get("update_check_enabled")
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
}

pub fn set_update_check_enabled(enabled: bool) {
    let mut data = load_settings();
    data.insert("update_check_enabled".to_string(), Value::Bool(enabled));
    save_settings(&data);
}

/// Açık mı ve son denetimden 24 saat geçti mi?
pub fn should_auto_check(now: Option<f64>) -> bool {
    if !update_check_enabled() {
        return false;
    }
    let data = load_settings();
    let Some(last) = data.get("last_update_check").and_then(|v| v.as_f64()) else {
        return true;
    };
    let now = now.unwrap_or_else(now_secs);
    (now - last) >= CHECK_INTERVAL_S
}

pub fn record_update_result(checked_at: Option<f64>, info: Option<&UpdateInfo>) {
    let mut data = load_settings();
    let ts = checked_at.unwrap_or_else(now_secs);
    data.insert("last_update_check".to_string(), serde_json::json!(ts));
    data.insert(
        "last_update_info".to_string(),
        info.map(|i| i.to_dict()).unwrap_or(Value::Null),
    );
    save_settings(&data);
}

pub fn cached_update_info() -> Option<UpdateInfo> {
    let data = load_settings();
    let raw = data.get("last_update_info")?;
    if !raw.is_object() {
        return None;
    }
    let tag = raw.get("tag").and_then(|v| v.as_str()).unwrap_or("");
    if tag.is_empty() {
        return None;
    }
    Some(UpdateInfo::from_dict(raw))
}

// ---------------------------------------------------------------------------
// Sürüm karşılaştırma
// ---------------------------------------------------------------------------

/// `'v0.5.0'` / `'0.5.0-beta.1'` → `[0, 5, 0]`. Ön ek/sonek yok sayılır.
pub fn parse_version(text: &str) -> Vec<i64> {
    let re = regex::Regex::new(r"^\s*[vV]?(\d+(?:\.\d+)*)").expect("geçerli sürüm regex'i");
    match re.captures(text) {
        Some(cap) => cap[1]
            .split('.')
            .map(|p| p.parse::<i64>().unwrap_or(0))
            .collect(),
        None => vec![0],
    }
}

/// Uzak sürüm mevcut sürümden yeni mi? (0.10 > 0.9 doğru çalışır)
pub fn is_newer(remote: &str, current: &str) -> bool {
    let mut r = parse_version(remote);
    let mut c = parse_version(current);
    let n = r.len().max(c.len());
    r.resize(n, 0);
    c.resize(n, 0);
    r > c
}

// ---------------------------------------------------------------------------
// GitHub API
// ---------------------------------------------------------------------------

/// GitHub yanıt gövdesini ayrıştırır (ağdan bağımsız, test edilebilir).
pub fn parse_release_json(raw: &[u8]) -> Result<UpdateInfo, UpdateCheckError> {
    let text = std::str::from_utf8(raw)
        .map_err(|_| UpdateCheckError("GitHub yanıtı geçerli JSON değil.".to_string()))?;
    let data: Value = serde_json::from_str(text)
        .map_err(|_| UpdateCheckError("GitHub yanıtı geçerli JSON değil.".to_string()))?;
    let Value::Object(obj) = data else {
        return Err(UpdateCheckError("Beklenmeyen GitHub yanıtı.".to_string()));
    };
    let tag = obj
        .get("tag_name")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if tag.is_empty() {
        return Err(UpdateCheckError("Sürüm etiketi bulunamadı.".to_string()));
    }
    let version = tag.trim_start_matches(['v', 'V']).to_string();
    let html_url = obj
        .get("html_url")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(RELEASES_PAGE)
        .to_string();
    let body = obj.get("body").and_then(|v| v.as_str()).unwrap_or("");
    let notes: String = body.chars().take(4000).collect();
    let name = obj
        .get("name")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(&tag)
        .to_string();
    let published_at = obj
        .get("published_at")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    Ok(UpdateInfo {
        version,
        tag,
        url: html_url,
        name,
        notes,
        published_at,
    })
}

pub fn fetch_latest_release(timeout_secs: f64) -> Result<UpdateInfo, UpdateCheckError> {
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs_f64(timeout_secs.max(0.1)))
        .build();
    let user_agent = format!("AbrekOptimizer/{}", env!("CARGO_PKG_VERSION"));
    let resp = match agent
        .get(RELEASES_API)
        .set("User-Agent", &user_agent)
        .set("Accept", "application/vnd.github+json")
        .call()
    {
        Ok(r) => r,
        Err(ureq::Error::Status(code, _)) => {
            return Err(UpdateCheckError(format!("GitHub API HTTP {}", code)));
        }
        Err(e) => {
            return Err(UpdateCheckError(format!("Ağ hatası: {}", e)));
        }
    };
    let mut raw: Vec<u8> = Vec::new();
    let mut reader = resp.into_reader().take(1_000_000);
    if let Err(e) = reader.read_to_end(&mut raw) {
        return Err(UpdateCheckError(format!("Ağ hatası: {}", e)));
    }
    parse_release_json(&raw)
}

/// En son sürümü denetler. `(yeni_sürüm_varsa_Info, en_son_Info)` döner.
///
/// `record` true ise son denetim zamanı/sonucu ayarlara yazılır.
pub fn check_for_update(
    current: &str,
    timeout_secs: f64,
    record: bool,
) -> Result<(Option<UpdateInfo>, UpdateInfo), UpdateCheckError> {
    let latest = fetch_latest_release(timeout_secs)?;
    let newer = if is_newer(&latest.version, current) {
        Some(latest.clone())
    } else {
        None
    };
    if record {
        record_update_result(Some(now_secs()), newer.as_ref());
    }
    Ok((newer, latest))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::{EnvGuard, TEST_ENV_LOCK};
    use std::path::PathBuf;

    fn temp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "abrek-update-test-{}-{}-{}",
            label,
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn opt_in_throttle_and_version_compare() {
        let _lock = TEST_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let tmp = temp_dir("settings");
        let _guard = EnvGuard::set(&[(
            "ABREK_CONFIG_DIR",
            tmp.join("config").to_string_lossy().to_string(),
        )]);
        assert!(!update_check_enabled());
        assert!(!should_auto_check(Some(1000.0)));
        assert!(cached_update_info().is_none());

        set_update_check_enabled(true);
        assert!(update_check_enabled());
        assert!(should_auto_check(Some(1000.0)));

        let info = UpdateInfo {
            version: "0.6.0".into(),
            tag: "v0.6.0".into(),
            name: "Test".into(),
            notes: "notlar".into(),
            ..Default::default()
        };
        record_update_result(Some(1000.0), Some(&info));
        assert_eq!(cached_update_info().unwrap(), info);
        assert!(!should_auto_check(Some(1000.0 + CHECK_INTERVAL_S - 1.0)));
        assert!(should_auto_check(Some(1000.0 + CHECK_INTERVAL_S)));
        record_update_result(Some(2000.0), None);
        assert!(cached_update_info().is_none());
        assert_eq!(
            load_settings().get("update_check_enabled"),
            Some(&Value::Bool(true))
        );

        set_update_check_enabled(false);
        assert!(!should_auto_check(Some(1e9)));

        assert_eq!(parse_version("v0.5.0"), vec![0, 5, 0]);
        assert_eq!(parse_version("0.5.0-beta.1"), vec![0, 5, 0]);
        assert_eq!(parse_version("bozuk"), vec![0]);
        assert!(is_newer("v0.10.0", "0.9.0"));
        assert!(!is_newer("0.5.0", "0.5.0"));
        assert!(!is_newer("0.4.9", "0.5.0"));
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn parse_release_json_payload_and_errors() {
        let raw = br#"{"tag_name":"v0.9.0","name":"Surum 0.9","html_url":"https://example.invalid/rel","body":"yenilikler","published_at":"2026-01-01T00:00:00Z"}"#;
        let info = parse_release_json(raw).unwrap();
        assert_eq!(info.version, "0.9.0");
        assert_eq!(info.tag, "v0.9.0");
        assert_eq!(info.name, "Surum 0.9");
        assert_eq!(info.url, "https://example.invalid/rel");
        assert_eq!(info.notes, "yenilikler");
        assert_eq!(info.published_at, "2026-01-01T00:00:00Z");

        // Varsayılanlar
        let min = parse_release_json(br#"{"tag_name":"V1.2.3"}"#).unwrap();
        assert_eq!(min.version, "1.2.3");
        assert_eq!(min.name, "V1.2.3");
        assert_eq!(min.url, RELEASES_PAGE);
        // Notlar 4000 karakterle sınırlanır
        let long_body = "a".repeat(5000);
        let long = parse_release_json(
            format!("{{\"tag_name\":\"v1\",\"body\":\"{}\"}}", long_body).as_bytes(),
        )
        .unwrap();
        assert_eq!(long.notes.chars().count(), 4000);

        assert!(parse_release_json(b"{bozuk").is_err());
        assert!(parse_release_json(b"[]").is_err());
        assert!(parse_release_json(b"{\"tag_name\":\"\"}").is_err());
        assert_eq!(
            parse_release_json(b"[]").unwrap_err(),
            UpdateCheckError("Beklenmeyen GitHub yanıtı.".to_string())
        );
        assert_eq!(
            parse_release_json(b"{\"tag_name\":\"\"}").unwrap_err(),
            UpdateCheckError("Sürüm etiketi bulunamadı.".to_string())
        );
        assert_eq!(
            parse_release_json(b"\xff\xfe").unwrap_err(),
            UpdateCheckError("GitHub yanıtı geçerli JSON değil.".to_string())
        );
        assert_eq!(GITHUB_REPO, "Abrek34/abrek-optimizer");
        assert!(RELEASES_API.starts_with("https://api.github.com/repos/Abrek34/abrek-optimizer/"));
        assert!(RELEASES_PAGE.starts_with("https://github.com/Abrek34/abrek-optimizer/"));
    }

    #[test]
    fn update_info_roundtrip_dict() {
        let info = UpdateInfo {
            version: "0.9.0".into(),
            tag: "v0.9.0".into(),
            url: "https://example.invalid".into(),
            name: "n".into(),
            notes: "b".into(),
            published_at: "t".into(),
        };
        let d = info.to_dict();
        assert_eq!(d["version"], "0.9.0");
        assert_eq!(UpdateInfo::from_dict(&d), info);
        let partial = serde_json::json!({"version": "1.0", "tag": "v1.0"});
        assert_eq!(UpdateInfo::from_dict(&partial).url, RELEASES_PAGE);
        assert_eq!(UpdateInfo::from_dict(&partial).name, "");
    }
}
