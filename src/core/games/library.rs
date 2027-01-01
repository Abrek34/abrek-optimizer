//! Küratörlü oyun profili kütüphanesi (10 oyun) ve kurulu Steam oyunları taraması.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use super::cache;
use super::models::{GameEntry, GameProfile};

/// Katalog verisi Python referans projesinden üretilmiş JSON'dan gömülür.
const CATALOG_JSON: &str = include_str!("../../../assets/games.json");

fn catalog() -> &'static Vec<GameProfile> {
    static CATALOG: OnceLock<Vec<GameProfile>> = OnceLock::new();
    CATALOG.get_or_init(|| {
        serde_json::from_str(CATALOG_JSON).expect("gömülü oyun kataloğu geçerli JSON olmalı")
    })
}

pub fn all_games() -> &'static [GameProfile] {
    catalog().as_slice()
}

/// İsimlendirme: Python tarafındaki `GAMES` sabitinin Rust karşılığı.
pub fn games() -> &'static [GameProfile] {
    catalog().as_slice()
}

pub fn by_id(game_id: &str) -> Option<&'static GameProfile> {
    catalog().iter().find(|g| g.id == game_id)
}

pub fn by_appid(appid: i64) -> Option<&'static GameProfile> {
    catalog().iter().find(|g| g.steam_appid == appid)
}

/// Türkçe İ/I dahil büyük/küçük harf duyarsız arama için sadeleştirir.
pub fn fold(text: &str) -> String {
    text.replace(['İ', 'I'], "i").to_lowercase()
}

/// Ad, etiket ve özette arama (Türkçe büyük/küçük harf duyarsız).
pub fn search(query: &str) -> Vec<&'static GameProfile> {
    let q = fold(query.trim());
    if q.is_empty() {
        return catalog().iter().collect();
    }
    let mut out = Vec::new();
    for g in catalog() {
        let hay = fold(&format!(
            "{} {} {} {} {}",
            g.name,
            g.summary,
            g.tags.join(" "),
            g.steam_appid,
            g.mode_label()
        ));
        if hay.contains(&q) {
            out.push(g);
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Kurulu Steam oyunları (appmanifest taraması)
// ---------------------------------------------------------------------------

fn vdf_field(text: &str, key: &str) -> String {
    let re = regex::Regex::new(&format!(r#""{}"\s*"([^"]*)""#, regex::escape(key)))
        .expect("geçerli VDF alan regex'i");
    re.captures(text)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_string())
        .unwrap_or_default()
}

fn parse_appmanifest(path: &Path, lib_root: &Path) -> Option<GameEntry> {
    let text = fs::read_to_string(path).ok()?;
    let appid: i64 = vdf_field(&text, "appid").parse().ok()?;
    let name = vdf_field(&text, "name");
    let install_dir = vdf_field(&text, "installdir");
    let size_bytes: u64 = vdf_field(&text, "SizeOnDisk").parse().unwrap_or(0);
    let proton = lib_root
        .join("steamapps")
        .join("compatdata")
        .join(appid.to_string())
        .is_dir();
    Some(GameEntry {
        appid,
        name,
        install_dir,
        installed: true,
        proton,
        size_bytes,
        library_path: lib_root.to_string_lossy().to_string(),
    })
}

/// Steam kütüphanelerindeki kurulu oyunları appmanifest dosyalarından okur.
pub fn scan_installed_games() -> Vec<GameEntry> {
    let mut games: Vec<GameEntry> = Vec::new();
    for lib in cache::steam_libraries() {
        let steamapps = lib.join("steamapps");
        let rd = match fs::read_dir(&steamapps) {
            Ok(r) => r,
            Err(_) => continue,
        };
        for entry in rd.flatten() {
            let p = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if !name.starts_with("appmanifest_") || !name.ends_with(".acf") {
                continue;
            }
            if let Some(g) = parse_appmanifest(&p, &lib) {
                games.push(g);
            }
        }
    }
    games.sort_by_key(|a| a.name.to_lowercase());
    let mut seen: BTreeMap<i64, ()> = BTreeMap::new();
    games.retain(|g| seen.insert(g.appid, ()).is_none());
    games
}

/// Kütüphane dışı yardımcı: kurulu Steam oyunlarının AppID → kütüphane eşlemesi.
pub fn installed_app_map() -> BTreeMap<i64, PathBuf> {
    cache::installed_apps()
}

#[cfg(test)]
mod tests {
    use super::super::launch;
    use super::super::tweaks;
    use super::*;

    #[test]
    fn library_integrity() {
        let games = all_games();
        assert_eq!(games.len(), 10);
        let ids: std::collections::HashSet<&str> = games.iter().map(|g| g.id.as_str()).collect();
        assert_eq!(ids.len(), games.len());
        let appids: std::collections::HashSet<i64> = games.iter().map(|g| g.steam_appid).collect();
        assert_eq!(appids.len(), games.len());
        for g in games {
            assert!(
                ["native", "proton", "either"].contains(&g.mode.as_str()),
                "{}",
                g.id
            );
            assert!(
                !g.name.is_empty()
                    && !g.summary.is_empty()
                    && g.accent.starts_with('#')
                    && !g.tags.is_empty()
                    && !g.graphics.is_empty()
                    && !g.tips.is_empty()
                    && !g.sources.is_empty()
                    && !g.tweak_ids.is_empty(),
                "{}",
                g.id
            );
            for tid in &g.tweak_ids {
                assert!(tweaks::get_tweak(tid).is_some(), "{}: {}", g.id, tid);
            }
            for (title, url) in &g.sources {
                assert!(
                    !title.is_empty() && url.starts_with("https://"),
                    "{}: {}",
                    g.id,
                    url
                );
            }
            let opts = g.launch_options();
            assert_eq!(opts.matches("%command%").count(), 1, "{}", g.id);
            assert!(launch::validate_launch(&opts).is_empty(), "{}", g.id);
            for preset in &g.launch_presets {
                assert!(
                    !preset.label.is_empty()
                        && !preset.description.is_empty()
                        && !preset.options.is_empty(),
                    "{}",
                    g.id
                );
                assert!(
                    launch::validate_launch(&preset.options).is_empty(),
                    "{}: {}",
                    g.id,
                    preset.label
                );
            }
        }
    }

    #[test]
    fn library_lookup_and_search() {
        let cs2 = by_id("cs2").unwrap();
        assert_eq!(cs2.steam_appid, 730);
        assert_eq!(cs2.mode, "native");
        assert_eq!(by_appid(990080).unwrap().id, "hogwarts-legacy");
        assert!(by_id("yok-boyle-oyun").is_none());
        assert!(by_appid(1).is_none());
        let ids = |q: &str| -> Vec<String> { search(q).iter().map(|g| g.id.clone()).collect() };
        assert_eq!(ids("hogwarts"), vec!["hogwarts-legacy"]);
        assert_eq!(ids("730"), vec!["cs2"]);
        assert_eq!(search("").len(), all_games().len());
        assert_eq!(search("  ").len(), all_games().len());
        assert!(search("REKABETÇİ").iter().any(|g| g.id == "cs2"));
        assert!(search("zzzz-olmayan-sey").is_empty());
    }

    #[test]
    fn hogwarts_extra_cache_paths() {
        let hw = by_id("hogwarts-legacy").unwrap();
        assert!(!hw.cache_extra.is_empty());
        let (rel, pattern) = &hw.cache_extra[0];
        assert!(rel
            .replace("{appid}", &hw.steam_appid.to_string())
            .ends_with("ProgramData/Hogwarts Legacy"));
        assert_eq!(pattern, "*.ushaderprecache");
    }
}
