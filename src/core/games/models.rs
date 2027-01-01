//! Oyun profilleri veri modelleri.

use serde::{Deserialize, Serialize};

use super::launch;

/// Donanım kademeleri (grafik tablosu filtreleri).
pub const TIER_LABELS: &[(&str, &str)] = &[
    ("all", "Tümü"),
    ("low", "6 GB VRAM"),
    ("mid", "8 GB VRAM"),
    ("high", "12 GB+ VRAM"),
];

/// Çalışma modu etiketleri.
pub const MODE_LABELS: &[(&str, &str)] = &[
    ("native", "Yerel Linux"),
    ("proton", "Proton"),
    ("either", "Yerel / Proton"),
];

pub fn tier_label(tier: &str) -> &str {
    TIER_LABELS
        .iter()
        .find(|(k, _)| *k == tier)
        .map(|(_, v)| *v)
        .unwrap_or(tier)
}

pub fn mode_label(mode: &str) -> &str {
    MODE_LABELS
        .iter()
        .find(|(k, _)| *k == mode)
        .map(|(_, v)| *v)
        .unwrap_or(mode)
}

fn default_gamescope_args() -> Vec<String> {
    vec!["-f".to_string()]
}

/// Yapılandırılmış Steam başlatma seçenekleri.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LaunchConfig {
    #[serde(default)]
    pub env: Vec<(String, String)>,
    #[serde(default)]
    pub wrappers: Vec<String>,
    #[serde(default)]
    pub game_args: Vec<String>,
    #[serde(default = "default_gamescope_args")]
    pub gamescope_args: Vec<String>,
    /// `abrek-optimizer --game <appid>` sarmalayıcısı.
    #[serde(default)]
    pub abrek_wrap: bool,
}

impl Default for LaunchConfig {
    fn default() -> Self {
        Self {
            env: Vec::new(),
            wrappers: Vec::new(),
            game_args: Vec::new(),
            gamescope_args: default_gamescope_args(),
            abrek_wrap: false,
        }
    }
}

/// Hazır başlatma seçeneği reçetesi.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LaunchPreset {
    pub label: String,
    pub description: String,
    pub options: String,
}

/// Oyun içi grafik ayarı önerisi.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GraphicsSetting {
    pub setting: String,
    pub value: String,
    pub why: String,
    #[serde(default = "default_tier")]
    pub tier: String,
}

fn default_tier() -> String {
    "all".to_string()
}

/// Tek bir oyun için küratörlü performans profili.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameProfile {
    pub id: String,
    pub name: String,
    pub steam_appid: i64,
    /// native | proton | either
    pub mode: String,
    pub accent: String,
    pub summary: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub tweak_ids: Vec<String>,
    #[serde(default)]
    pub launch: LaunchConfig,
    #[serde(default)]
    pub launch_presets: Vec<LaunchPreset>,
    #[serde(default)]
    pub graphics: Vec<GraphicsSetting>,
    #[serde(default)]
    pub tips: Vec<String>,
    #[serde(default)]
    pub known_issues: Vec<String>,
    #[serde(default)]
    pub proton_notes: String,
    /// (steamapps altındaki göreli klasör şablonu, dosya glob'u) — ek shader cache konumları.
    #[serde(default)]
    pub cache_extra: Vec<(String, String)>,
    /// (başlık, URL) kaynaklar.
    #[serde(default)]
    pub sources: Vec<(String, String)>,
}

impl GameProfile {
    /// Önerilen birincil başlatma seçenekleri (LaunchConfig'ten üretilir).
    pub fn launch_options(&self) -> String {
        launch::build_launch_options(&self.launch, Some(self.steam_appid)).unwrap_or_default()
    }

    pub fn mode_label(&self) -> &str {
        mode_label(&self.mode)
    }
}

/// Kurulu Steam oyunu (appmanifest taraması).
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct GameEntry {
    pub appid: i64,
    pub name: String,
    pub install_dir: String,
    pub installed: bool,
    pub proton: bool,
    pub size_bytes: u64,
    pub library_path: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_and_defaults() {
        assert_eq!(mode_label("native"), "Yerel Linux");
        assert_eq!(mode_label("proton"), "Proton");
        assert_eq!(mode_label("either"), "Yerel / Proton");
        assert_eq!(mode_label("bilinmeyen"), "bilinmeyen");
        assert_eq!(tier_label("low"), "6 GB VRAM");
        assert_eq!(tier_label("mid"), "8 GB VRAM");
        assert_eq!(tier_label("high"), "12 GB+ VRAM");
        assert_eq!(tier_label("all"), "Tümü");

        let cfg = LaunchConfig::default();
        assert_eq!(cfg.gamescope_args, vec!["-f".to_string()]);
        assert!(cfg.wrappers.is_empty());
        assert!(!cfg.abrek_wrap);

        // Geriye dönük uyumluluk: eski JSON'da gamescope_args/abrek_wrap yoksa varsayılan gelir.
        let parsed: LaunchConfig = serde_json::from_str(r#"{"wrappers":["mangohud"]}"#).unwrap();
        assert_eq!(parsed.gamescope_args, vec!["-f".to_string()]);
        assert!(!parsed.abrek_wrap);
        assert_eq!(parsed.wrappers, vec!["mangohud".to_string()]);
    }
}
