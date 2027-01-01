use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;

static INDEX: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);

fn desktop_dirs() -> Vec<PathBuf> {
    let home = crate::core::paths::home_dir();
    vec![
        PathBuf::from("/usr/share/applications"),
        PathBuf::from("/usr/local/share/applications"),
        home.join(".local/share/applications"),
        PathBuf::from("/var/lib/flatpak/exports/share/applications"),
        home.join(".local/share/flatpak/exports/share/applications"),
    ]
}

fn read_icon_from_desktop(path: &Path) -> String {
    let text = match fs::read_to_string(path) {
        Ok(t) => t,
        Err(_) => return String::new(),
    };
    let mut in_main = false;
    for line in text.lines() {
        let s = line.trim();
        if s.starts_with('[') && s.ends_with(']') {
            in_main = s == "[Desktop Entry]";
            continue;
        }
        if in_main && s.starts_with("Icon=") {
            return s
                .split_once('=')
                .map(|x| x.1)
                .unwrap_or("")
                .trim()
                .to_string();
        }
    }
    String::new()
}

fn build_index() -> HashMap<String, String> {
    let mut map = HashMap::new();
    let mut desktops: Vec<PathBuf> = Vec::new();
    for d in desktop_dirs() {
        if d.exists() {
            if let Ok(rd) = fs::read_dir(d) {
                for e in rd.flatten() {
                    let p = e.path();
                    if p.extension().and_then(|s| s.to_str()) == Some("desktop") {
                        desktops.push(p);
                    }
                }
            }
        }
    }
    // Try pacman -Qo for system desktops
    if which::which("pacman").is_ok() {
        let re = regex::Regex::new(r"^(.+?) is owned by (\S+)\s").unwrap();
        let sys: Vec<String> = desktops
            .iter()
            .filter(|p| p.to_string_lossy().starts_with("/usr"))
            .map(|p| p.to_string_lossy().to_string())
            .collect();
        for chunk in sys.chunks(200) {
            let mut cmd = Command::new("pacman");
            cmd.arg("-Qo");
            for f in chunk {
                cmd.arg(f);
            }
            cmd.env("LC_ALL", "C").env("LANG", "C");
            if let Ok(o) = cmd.output() {
                for line in String::from_utf8_lossy(&o.stdout).lines() {
                    if let Some(m) = re.captures(line) {
                        let path = m.get(1).unwrap().as_str().trim_end_matches(',').to_string();
                        let pkg = m.get(2).unwrap().as_str().to_string();
                        let icon = read_icon_from_desktop(Path::new(&path));
                        if !icon.is_empty() {
                            map.entry(pkg).or_insert(icon);
                        }
                    }
                }
            }
        }
    }
    // user desktops heuristic
    for d in &desktops {
        let s = d.to_string_lossy().to_string();
        if s.starts_with("/usr") || s.starts_with("/var") {
            continue;
        }
        let icon = read_icon_from_desktop(d);
        if icon.is_empty() {
            continue;
        }
        let candidate = d
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase();
        let candidate = candidate
            .split('.')
            .next_back()
            .unwrap_or(&candidate)
            .to_string();
        map.entry(candidate).or_insert(icon);
    }
    map
}

pub fn icon_name_for_package(pkg: &str) -> String {
    let mut guard = INDEX.lock().unwrap();
    if guard.is_none() {
        *guard = Some(build_index());
    }
    let map = guard.as_ref().unwrap();
    if let Some(v) = map.get(pkg) {
        return v.clone();
    }
    let lower = pkg.to_lowercase();
    for variant in [
        lower.clone(),
        lower.replace("-bin", ""),
        lower.replace("-git", ""),
        lower.replace("-stable", ""),
        lower.replace("-beta", ""),
        lower.split('-').next().unwrap_or(&lower).to_string(),
    ] {
        if let Some(v) = map.get(&variant) {
            return v.clone();
        }
    }
    pkg.to_string()
}

pub fn clear_cache() {
    let mut guard = INDEX.lock().unwrap();
    *guard = None;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_entry_icon_is_parsed_from_main_group_only() {
        let tmp = std::env::temp_dir().join(format!(
            "abrek-iconres-test-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        let p = tmp.join("app.desktop");
        fs::write(
            &p,
            "[Desktop Entry]\nName=App\nIcon=my-icon\n[Desktop Action x]\nIcon=wrong\n",
        )
        .unwrap();
        assert_eq!(read_icon_from_desktop(&p), "my-icon");
        fs::write(
            &p,
            "[Desktop Action x]\nIcon=wrong\n[Desktop Entry]\nName=App\n",
        )
        .unwrap();
        assert_eq!(read_icon_from_desktop(&p), "");
        assert_eq!(read_icon_from_desktop(&tmp.join("yok.desktop")), "");
        let _ = fs::remove_dir_all(&tmp);
    }
}
