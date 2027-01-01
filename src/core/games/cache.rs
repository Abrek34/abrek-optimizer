//! Steam kütüphane taraması, shader önbelleği ve ortam değişkeni yardımcıları.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::core::paths;
use crate::core::privops::PrivCommand;

use super::models::GameProfile;

fn lib_path_re() -> regex::Regex {
    regex::Regex::new(r#"^\s*"path"\s+"([^"]+)"\s*$"#).expect("geçerli libraryfolders regex'i")
}

// ---------------------------------------------------------------------------
// Steam kütüphaneleri
// ---------------------------------------------------------------------------

pub fn config_home() -> PathBuf {
    paths::config_home()
}

/// Shader cache limitlerinin yazıldığı environment.d dosyası.
pub fn shader_env_file() -> PathBuf {
    config_home()
        .join("environment.d")
        .join("abrek-gaming.conf")
}

/// Olası Steam kök dizinleri (yerel + Flatpak).
pub fn steam_root_candidates() -> Vec<PathBuf> {
    let home = paths::home_dir();
    let xdg_data = paths::data_home();
    vec![
        xdg_data.join("Steam"),
        home.join(".steam/steam"),
        home.join(".steam/root"),
        home.join(".var/app/com.valvesoftware.Steam/.local/share/Steam"),
        home.join(".var/app/com.valvesoftware.Steam/data/Steam"),
    ]
}

/// `libraryfolders.vdf` içindeki `"path"` satırlarını döndürür.
pub fn parse_library_folders(vdf_path: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    let text = match fs::read_to_string(vdf_path) {
        Ok(t) => t,
        Err(_) => return out,
    };
    let re = lib_path_re();
    for line in text.lines() {
        let Some(cap) = re.captures(line) else {
            continue;
        };
        let Some(raw) = cap.get(1) else { continue };
        let p = PathBuf::from(raw.as_str());
        if !out.contains(&p) {
            out.push(p);
        }
    }
    out
}

fn steam_libraries_in(roots: &[PathBuf]) -> Vec<PathBuf> {
    let mut libs: Vec<PathBuf> = Vec::new();
    for root in roots {
        let mut candidates = vec![root.clone()];
        candidates.extend(parse_library_folders(
            &root.join("steamapps").join("libraryfolders.vdf"),
        ));
        for lib in candidates {
            if !lib.join("steamapps").is_dir() {
                continue;
            }
            if !libs.contains(&lib) {
                libs.push(lib);
            }
        }
    }
    libs
}

/// `steamapps` içeren kütüphane köklerini döndürür.
///
/// `roots` verilmezse bilinen Steam kökleri taranır; her kökün
/// `steamapps/libraryfolders.vdf` dosyasındaki ek kütüphaneler de eklenir.
pub fn steam_libraries() -> Vec<PathBuf> {
    let roots: Vec<PathBuf> = steam_root_candidates()
        .into_iter()
        .filter(|r| r.is_dir())
        .collect();
    steam_libraries_in(&roots)
}

/// Verilen köklerden kütüphaneleri çözer (testler için).
pub fn steam_libraries_from(roots: &[PathBuf]) -> Vec<PathBuf> {
    steam_libraries_in(roots)
}

/// Kurulu Steam oyunları: `{appid: kütüphane kökü}`.
pub fn installed_apps_in(libraries: &[PathBuf]) -> BTreeMap<i64, PathBuf> {
    let mut found: BTreeMap<i64, PathBuf> = BTreeMap::new();
    let re = regex::Regex::new(r"^appmanifest_(\d+)\.acf$").expect("geçerli appmanifest regex'i");
    for lib in libraries {
        let steamapps = lib.join("steamapps");
        let rd = match fs::read_dir(&steamapps) {
            Ok(r) => r,
            Err(_) => continue,
        };
        for entry in rd.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if let Some(cap) = re.captures(&name) {
                if let Some(id) = cap.get(1).and_then(|m| m.as_str().parse::<i64>().ok()) {
                    found.entry(id).or_insert_with(|| lib.clone());
                }
            }
        }
    }
    found
}

/// Kurulu Steam oyunları (bilinen kütüphaneler taranır).
pub fn installed_apps() -> BTreeMap<i64, PathBuf> {
    installed_apps_in(&steam_libraries())
}

pub fn is_installed_in(appid: i64, libraries: &[PathBuf]) -> bool {
    installed_apps_in(libraries).contains_key(&appid)
}

pub fn is_installed(appid: i64) -> bool {
    installed_apps().contains_key(&appid)
}

pub fn steam_run_url(appid: i64) -> String {
    format!("steam://rungameid/{}", appid)
}

// ---------------------------------------------------------------------------
// Oyun başına shader önbelleği
// ---------------------------------------------------------------------------

fn wildcard_match(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let mut star: Option<usize> = None;
    let mut star_ti = 0usize;
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            pi += 1;
            star_ti = ti;
        } else if let Some(s) = star {
            pi = s + 1;
            star_ti += 1;
            ti = star_ti;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

fn collect_files_recursive(dir: &Path, out: &mut Vec<PathBuf>) {
    let rd = match fs::read_dir(dir) {
        Ok(r) => r,
        Err(_) => return,
    };
    for entry in rd.flatten() {
        let p = entry.path();
        let md = match fs::symlink_metadata(&p) {
            Ok(m) => m,
            Err(_) => continue,
        };
        if md.file_type().is_dir() {
            collect_files_recursive(&p, out);
        } else {
            out.push(p);
        }
    }
}

fn rglob_pattern(dir: &Path, pattern: &str, out: &mut Vec<PathBuf>) {
    let rd = match fs::read_dir(dir) {
        Ok(r) => r,
        Err(_) => return,
    };
    for entry in rd.flatten() {
        let p = entry.path();
        let md = match fs::symlink_metadata(&p) {
            Ok(m) => m,
            Err(_) => continue,
        };
        if md.file_type().is_dir() {
            rglob_pattern(&p, pattern, out);
        } else {
            let name = entry.file_name();
            if wildcard_match(pattern, &name.to_string_lossy()) {
                out.push(p);
            }
        }
    }
}

fn cache_files_for_library(game: &GameProfile, lib: &Path) -> Vec<PathBuf> {
    let steamapps = lib.join("steamapps");
    let mut files: Vec<PathBuf> = Vec::new();

    let base = steamapps
        .join("shadercache")
        .join(game.steam_appid.to_string());
    if base.is_dir() {
        collect_files_recursive(&base, &mut files);
    }

    for (rel_dir, pattern) in &game.cache_extra {
        let rel = rel_dir.replace("{appid}", &game.steam_appid.to_string());
        let folder = steamapps.join(rel);
        if !folder.is_dir() {
            continue;
        }
        let mut found: Vec<PathBuf> = Vec::new();
        rglob_pattern(&folder, pattern, &mut found);
        found.sort();
        for p in found {
            let is_file = fs::symlink_metadata(&p)
                .map(|m| m.file_type().is_file() || m.file_type().is_symlink())
                .unwrap_or(false);
            if is_file {
                files.push(p);
            }
        }
    }
    files
}

/// Oyunun silinecek shader önbellek dosyaları (klasörler değil).
pub fn shader_cache_files_in(game: &GameProfile, libraries: &[PathBuf]) -> Vec<PathBuf> {
    let mut seen: Vec<PathBuf> = Vec::new();
    let mut out: Vec<PathBuf> = Vec::new();
    for lib in libraries {
        for f in cache_files_for_library(game, lib) {
            if !seen.contains(&f) {
                seen.push(f.clone());
                out.push(f);
            }
        }
    }
    out
}

/// Oyunun silinecek shader önbellek dosyaları (bilinen kütüphaneler taranır).
pub fn shader_cache_files(game: &GameProfile) -> Vec<PathBuf> {
    shader_cache_files_in(game, &steam_libraries())
}

fn lstat_size(p: &Path) -> u64 {
    fs::symlink_metadata(p).map(|m| m.len()).unwrap_or(0)
}

pub fn shader_cache_size_in(game: &GameProfile, libraries: &[PathBuf]) -> u64 {
    shader_cache_files_in(game, libraries)
        .iter()
        .map(|f| lstat_size(f))
        .sum()
}

pub fn shader_cache_size(game: &GameProfile) -> u64 {
    shader_cache_size_in(game, &steam_libraries())
}

/// Yalnızca dosyaları siler; klasörlere dokunmaz. `(freed_bytes, errors)`.
pub fn clean_shader_cache_in(game: &GameProfile, libraries: &[PathBuf]) -> (u64, Vec<String>) {
    let mut freed: u64 = 0;
    let mut errors: Vec<String> = Vec::new();
    for f in shader_cache_files_in(game, libraries) {
        let size = match fs::symlink_metadata(&f) {
            Ok(m) => m.len(),
            Err(e) => {
                errors.push(format!(
                    "{}: {}",
                    f.file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_default(),
                    e
                ));
                continue;
            }
        };
        match fs::remove_file(&f) {
            Ok(()) => {
                if fs::symlink_metadata(&f).is_err() {
                    freed += size;
                }
            }
            Err(e) => errors.push(format!(
                "{}: {}",
                f.file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default(),
                e
            )),
        }
    }
    (freed, errors)
}

/// Oyunun shader önbelleğini bilinen kütüphanelerden temizler.
pub fn clean_shader_cache(game: &GameProfile) -> (u64, Vec<String>) {
    clean_shader_cache_in(game, &steam_libraries())
}

// ---------------------------------------------------------------------------
// Shader cache ortam değişkeni (environment.d/abrek-gaming.conf)
// ---------------------------------------------------------------------------

pub fn shader_env_lines(gpu_vendor: &str) -> Vec<String> {
    if gpu_vendor.eq_ignore_ascii_case("NVIDIA") {
        return vec![
            "__GL_SHADER_DISK_CACHE_SIZE=12000000000".to_string(),
            "__GL_SHADER_DISK_CACHE_SKIP_CLEANUP=1".to_string(),
        ];
    }
    vec!["MESA_SHADER_CACHE_MAX_SIZE=12G".to_string()]
}

/// `~/.config/environment.d/abrek-gaming.conf` yazan komut (sudo gerekmez).
///
/// AMD/Intel için Mesa limiti, NVIDIA için GL shader disk cache limiti yazılır.
/// Değişiklik bir sonraki oturum açılışında etkin olur.
pub fn cmd_shader_cache_env(gpu_vendor: &str) -> PrivCommand {
    let is_nvidia = gpu_vendor.eq_ignore_ascii_case("NVIDIA");
    let mut lines = vec![
        "# Abrek Optimizer — oyun shader önbelleği limitleri (yeniden oturum açınca etkin)"
            .to_string(),
    ];
    lines.extend(shader_env_lines(gpu_vendor));
    if is_nvidia {
        lines.push("# SKIP_CLEANUP=1: limit aşımında eski girdilerin silinmesini engeller (stutter azalır)".to_string());
    }
    let body = lines.join("\n");
    let label = if is_nvidia {
        "NVIDIA shader cache limiti (12 GB)"
    } else {
        "Mesa shader cache limiti (12 GB)"
    };
    let script = format!(
        "dir=\"${{XDG_CONFIG_HOME:-$HOME/.config}}/environment.d\"\nmkdir -p \"$dir\"\ncat > \"$dir/abrek-gaming.conf\" <<'EOF'\n{body}\nEOF\necho \"{label} yazıldı: $dir/abrek-gaming.conf (yeniden oturum açınca etkin)\""
    );
    PrivCommand::new(vec!["bash".to_string(), "-lc".to_string(), script], vec![])
}

/// Shader cache ortam değişkeni yapılandırılmış mı?
pub fn has_shader_cache_env(gpu_vendor: &str) -> bool {
    let Ok(text) = fs::read_to_string(shader_env_file()) else {
        return false;
    };
    if gpu_vendor.eq_ignore_ascii_case("NVIDIA") {
        text.contains("__GL_SHADER_DISK_CACHE_SIZE=")
    } else {
        text.contains("MESA_SHADER_CACHE_MAX_SIZE=")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unique_tmp(label: &str) -> PathBuf {
        let base = std::env::temp_dir().join(format!(
            "abrek-cache-test-{}-{}-{}",
            label,
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();
        base
    }

    fn make_steam(tmp: &Path) -> (PathBuf, PathBuf) {
        let root = tmp.join("Steam");
        let root2 = tmp.join("SteamLibrary");
        fs::create_dir_all(root.join("steamapps")).unwrap();
        fs::create_dir_all(root2.join("steamapps")).unwrap();
        let vdf = format!(
            "\"libraryfolders\"\n{{\n\t\"0\"\n\t{{\n\t\t\"path\"\t\t\"{}\"\n\t}}\n\t\"1\"\n\t{{\n\t\t\"path\"\t\t\"{}\"\n\t}}\n}}\n",
            root.to_string_lossy(),
            root2.to_string_lossy()
        );
        fs::write(root.join("steamapps/libraryfolders.vdf"), vdf).unwrap();
        fs::write(
            root.join("steamapps/appmanifest_990080.acf"),
            "\"AppState\" { \"appid\" \"990080\" }",
        )
        .unwrap();
        fs::write(
            root2.join("steamapps/appmanifest_730.acf"),
            "\"AppState\" { \"appid\" \"730\" }",
        )
        .unwrap();
        (root, root2)
    }

    #[test]
    fn steam_libraries_and_installed_apps() {
        let tmp = unique_tmp("steam");
        let (root, root2) = make_steam(&tmp);
        assert_eq!(
            parse_library_folders(&root.join("steamapps/libraryfolders.vdf")),
            vec![root.clone(), root2.clone()]
        );
        let libs = steam_libraries_from(std::slice::from_ref(&root));
        assert_eq!(libs, vec![root.clone(), root2.clone()]);
        let installed = installed_apps_in(&libs);
        assert_eq!(installed.len(), 2);
        assert_eq!(installed.get(&730), Some(&root2));
        assert!(is_installed_in(990080, &libs));
        assert!(!is_installed_in(570, &libs));
        assert_eq!(steam_run_url(730), "steam://rungameid/730");
        assert!(parse_library_folders(&tmp.join("yok.vdf")).is_empty());
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn shader_cache_files_size_and_clean() {
        let tmp = unique_tmp("shader");
        let (root, _root2) = make_steam(&tmp);
        let game = crate::core::games::library::by_id("hogwarts-legacy").unwrap();

        let base = root.join("steamapps/shadercache/990080");
        fs::create_dir_all(base.join("sub")).unwrap();
        fs::write(base.join("a.bin"), vec![b'x'; 100]).unwrap();
        fs::write(base.join("sub/b.bin"), vec![b'y'; 50]).unwrap();

        let hw_dir =
            root.join("steamapps/compatdata/990080/pfx/drive_c/ProgramData/Hogwarts Legacy");
        fs::create_dir_all(hw_dir.join("nested")).unwrap();
        fs::write(hw_dir.join("one.ushaderprecache"), vec![b'z'; 30]).unwrap();
        fs::write(hw_dir.join("ignore.txt"), vec![b'n'; 10]).unwrap();
        fs::write(hw_dir.join("nested/two.ushaderprecache"), vec![b'w'; 20]).unwrap();

        let libs = vec![root.clone()];
        let files = shader_cache_files_in(game, &libs);
        let mut names: Vec<String> = files
            .iter()
            .map(|f| f.file_name().unwrap().to_string_lossy().to_string())
            .collect();
        names.sort();
        assert_eq!(
            names,
            vec![
                "a.bin",
                "b.bin",
                "one.ushaderprecache",
                "two.ushaderprecache"
            ]
        );
        assert_eq!(shader_cache_size_in(game, &libs), 200);

        let (freed, errors) = clean_shader_cache_in(game, &libs);
        assert!(errors.is_empty());
        assert_eq!(freed, 200);
        assert!(shader_cache_files_in(game, &libs).is_empty());
        assert_eq!(shader_cache_size_in(game, &libs), 0);
        assert!(base.is_dir());
        assert!(hw_dir.join("nested").is_dir());
        assert!(hw_dir.join("ignore.txt").is_file());
        assert!(!hw_dir.join("one.ushaderprecache").exists());
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn shader_env_helpers() {
        let _lock = paths::TEST_ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let tmp = unique_tmp("env");
        let _guard =
            paths::EnvGuard::set(&[("XDG_CONFIG_HOME", tmp.to_string_lossy().to_string())]);
        assert_eq!(
            shader_env_file(),
            tmp.join("environment.d/abrek-gaming.conf")
        );
        assert_eq!(
            shader_env_lines("AMD"),
            vec!["MESA_SHADER_CACHE_MAX_SIZE=12G"]
        );
        assert_eq!(
            shader_env_lines("Intel"),
            vec!["MESA_SHADER_CACHE_MAX_SIZE=12G"]
        );
        let nv = shader_env_lines("NVIDIA");
        assert!(nv
            .iter()
            .any(|l| l.contains("__GL_SHADER_DISK_CACHE_SIZE=")));
        assert!(nv
            .iter()
            .any(|l| l == "__GL_SHADER_DISK_CACHE_SKIP_CLEANUP=1"));

        let cmd = cmd_shader_cache_env("AMD");
        assert_eq!(cmd.argv[0], "bash");
        assert_eq!(cmd.argv[1], "-lc");
        assert!(cmd.argv[2].contains("MESA_SHADER_CACHE_MAX_SIZE=12G"));
        assert!(cmd.argv[2].contains("environment.d"));
        assert!(cmd.argv[2].contains("abrek-gaming.conf"));
        assert!(cmd_shader_cache_env("NVIDIA").argv[2]
            .contains("__GL_SHADER_DISK_CACHE_SIZE=12000000000"));

        assert!(!has_shader_cache_env("AMD"));
        fs::create_dir_all(tmp.join("environment.d")).unwrap();
        fs::write(
            tmp.join("environment.d/abrek-gaming.conf"),
            "MESA_SHADER_CACHE_MAX_SIZE=12G\n",
        )
        .unwrap();
        assert!(has_shader_cache_env("AMD"));
        assert!(!has_shader_cache_env("NVIDIA"));
        let _ = fs::remove_dir_all(&tmp);
    }
}
