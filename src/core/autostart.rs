use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::core::paths;

#[derive(Debug, Clone)]
pub struct AutostartEntry {
    pub name: String,
    pub path: PathBuf,
    pub exec_cmd: String,
    pub enabled: bool,
    pub comment: String,
    pub source: String, // "xdg" | "systemd"
    pub icon: String,
}

fn parse_desktop(p: &Path) -> Option<AutostartEntry> {
    let text = fs::read_to_string(p).ok()?;
    let mut name = String::new();
    let mut exec_cmd = String::new();
    let mut comment = String::new();
    let mut icon = String::new();
    let mut hidden = false;
    let mut enabled_key = true;
    let mut in_main = false;
    let mut only_show_in: Vec<String> = Vec::new();
    let mut not_show_in: Vec<String> = Vec::new();

    for line in text.lines() {
        let s = line.trim();
        if s.starts_with('[') && s.ends_with(']') {
            in_main = s == "[Desktop Entry]";
            continue;
        }
        if !in_main || !s.contains('=') || s.starts_with('#') {
            continue;
        }
        let mut parts = s.splitn(2, '=');
        let k = parts.next().unwrap_or("").trim();
        let v = parts.next().unwrap_or("").trim();
        let base_k = k.split('[').next().unwrap_or(k);
        match base_k {
            "Name" => {
                if name.is_empty() || k.contains('[') {
                    name = v.to_string();
                }
            }
            "Exec" => exec_cmd = v.to_string(),
            "Comment" => {
                if comment.is_empty() || k.contains('[') {
                    comment = v.to_string();
                }
            }
            "Icon" => icon = v.to_string(),
            "Hidden" if k == "Hidden" => hidden = v.eq_ignore_ascii_case("true"),
            "X-GNOME-Autostart-enabled" if k == "X-GNOME-Autostart-enabled" => {
                enabled_key = !v.eq_ignore_ascii_case("false");
            }
            "OnlyShowIn" if k == "OnlyShowIn" => {
                only_show_in = v
                    .trim_end_matches(';')
                    .split(';')
                    .filter(|x| !x.trim().is_empty())
                    .map(|x| x.trim().to_string())
                    .collect();
            }
            "NotShowIn" if k == "NotShowIn" => {
                not_show_in = v
                    .trim_end_matches(';')
                    .split(';')
                    .filter(|x| !x.trim().is_empty())
                    .map(|x| x.trim().to_string())
                    .collect();
            }
            _ => {}
        }
    }

    if !only_show_in.is_empty() || !not_show_in.is_empty() {
        let mut de_info: Vec<String> = Vec::new();
        if !only_show_in.is_empty() {
            de_info.push(format!("Yalnızca: {}", only_show_in.join(",")));
        }
        if !not_show_in.is_empty() {
            de_info.push(format!("Hariç: {}", not_show_in.join(",")));
        }
        let suffix = de_info.join(" | ");
        comment = if comment.is_empty() {
            suffix
        } else {
            format!("{}  [{}]", comment, suffix)
        };
    }

    Some(AutostartEntry {
        name: if name.is_empty() {
            p.file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string()
        } else {
            name
        },
        path: p.to_path_buf(),
        exec_cmd,
        enabled: (!hidden) && enabled_key,
        comment,
        icon,
        source: "xdg".to_string(),
    })
}

pub fn list_xdg_autostart(dirs: Option<Vec<PathBuf>>) -> Vec<AutostartEntry> {
    let dirs = dirs.unwrap_or_else(|| {
        vec![
            PathBuf::from("/etc/xdg/autostart"),
            paths::home_dir().join(".config/autostart"),
        ]
    });
    let mut entries: std::collections::BTreeMap<String, AutostartEntry> =
        std::collections::BTreeMap::new();
    for d in dirs {
        if !d.is_dir() {
            continue;
        }
        if let Ok(rd) = fs::read_dir(&d) {
            for ent in rd.flatten() {
                let path = ent.path();
                if path.extension().and_then(|s| s.to_str()) == Some("desktop") {
                    if let Some(e) = parse_desktop(&path) {
                        let key = path
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .to_string();
                        // Later dirs (user) shadow earlier (system), matching Python order.
                        entries.insert(key, e);
                    }
                }
            }
        }
    }
    let mut out: Vec<AutostartEntry> = entries.into_values().collect();
    out.sort_by_key(|a| a.name.to_lowercase());
    out
}

pub fn set_xdg_enabled(entry: &AutostartEntry, enabled: bool) -> Result<PathBuf, String> {
    let user_dir = paths::home_dir().join(".config/autostart");
    fs::create_dir_all(&user_dir).map_err(|e| e.to_string())?;
    let target = user_dir.join(entry.path.file_name().unwrap_or_default());
    if !target.exists() {
        let src = fs::read_to_string(&entry.path).map_err(|e| e.to_string())?;
        fs::write(&target, src).map_err(|e| e.to_string())?;
    }
    let lines: Vec<String> = fs::read_to_string(&target)
        .map_err(|e| e.to_string())?
        .lines()
        .map(|s| s.to_string())
        .collect();
    let mut out: Vec<String> = Vec::new();
    let mut seen_hidden = false;
    let mut in_main = false;
    for line in lines {
        let s = line.trim().to_string();
        if s.starts_with('[') && s.ends_with(']') {
            if in_main && !seen_hidden {
                out.push(format!("Hidden={}", if enabled { "false" } else { "true" }));
                seen_hidden = true;
            }
            in_main = s == "[Desktop Entry]";
            out.push(line);
            continue;
        }
        if in_main && s.starts_with("Hidden=") {
            out.push(format!("Hidden={}", if enabled { "false" } else { "true" }));
            seen_hidden = true;
        } else {
            out.push(line);
        }
    }
    if in_main && !seen_hidden {
        out.push(format!("Hidden={}", if enabled { "false" } else { "true" }));
    }
    fs::write(&target, out.join("\n") + "\n").map_err(|e| e.to_string())?;
    Ok(target)
}

pub fn remove_user_override(entry: &AutostartEntry) -> bool {
    let user_target = paths::home_dir()
        .join(".config/autostart")
        .join(entry.path.file_name().unwrap_or_default());
    if user_target.is_file() {
        fs::remove_file(user_target).is_ok()
    } else {
        false
    }
}

pub fn has_cmd(name: &str) -> bool {
    which::which(name).is_ok()
}

pub fn list_systemd_user_units() -> Vec<AutostartEntry> {
    if !has_cmd("systemctl") {
        return Vec::new();
    }
    let out = Command::new("systemctl")
        .args([
            "--user",
            "list-unit-files",
            "--type=service",
            "--no-legend",
            "--no-pager",
        ])
        .output();
    let out = match out {
        Ok(o) => o,
        Err(_) => return Vec::new(),
    };
    let text = String::from_utf8_lossy(&out.stdout);
    let mut entries = Vec::new();
    for line in text.lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() < 2 {
            continue;
        }
        let unit = parts[0];
        let state = parts[1];
        entries.push(AutostartEntry {
            name: unit.to_string(),
            path: PathBuf::from(unit),
            exec_cmd: String::new(),
            enabled: matches!(state, "enabled" | "enabled-runtime" | "static" | "alias"),
            comment: state.to_string(),
            source: "systemd".to_string(),
            icon: String::new(),
        });
    }
    entries
}

pub fn set_systemd_enabled(unit: &str, enabled: bool) -> Result<(), String> {
    let action = if enabled { "enable" } else { "disable" };
    let out = Command::new("systemctl")
        .args(["--user", action, unit])
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::{EnvGuard, TEST_ENV_LOCK};

    fn temp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "abrek-autostart-test-{}-{}-{}",
            label,
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn parse_desktop_basic_fields() {
        let tmp = temp_dir("parse");
        let p = tmp.join("test.desktop");
        fs::write(
            &p,
            "[Desktop Entry]\nName=Test App\nExec=/usr/bin/test-app\nComment=A test application\nIcon=test-icon\nHidden=false\n",
        )
        .unwrap();
        let e = parse_desktop(&p).expect("ayrıştırılmalı");
        assert_eq!(e.name, "Test App");
        assert_eq!(e.exec_cmd, "/usr/bin/test-app");
        assert_eq!(e.comment, "A test application");
        assert!(e.enabled);
        assert_eq!(e.icon, "test-icon");
        assert_eq!(e.source, "xdg");
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn parse_desktop_hidden_and_disabled() {
        let tmp = temp_dir("hidden");
        let p = tmp.join("hidden.desktop");
        fs::write(
            &p,
            "[Desktop Entry]\nName=Hidden App\nExec=/usr/bin/hidden\nHidden=true\n",
        )
        .unwrap();
        let e = parse_desktop(&p).unwrap();
        assert!(!e.enabled);

        fs::write(
            &p,
            "[Desktop Entry]\nName=Disabled\nExec=x\nX-GNOME-Autostart-enabled=false\n",
        )
        .unwrap();
        assert!(!parse_desktop(&p).unwrap().enabled);

        // Hidden yalnızca [Desktop Entry] grubunda geçerli.
        fs::write(
            &p,
            "[Desktop Entry]\nName=Plain\nExec=x\n[Other]\nHidden=true\n",
        )
        .unwrap();
        assert!(parse_desktop(&p).unwrap().enabled);
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn parse_desktop_locale_and_show_in() {
        let tmp = temp_dir("locale");
        let p = tmp.join("loc.desktop");
        fs::write(
            &p,
            "[Desktop Entry]\nName=Base\nName[tr]=Türkçe\nExec=app\nOnlyShowIn=KDE;\nNotShowIn=GNOME;\n",
        )
        .unwrap();
        let e = parse_desktop(&p).unwrap();
        assert_eq!(e.name, "Türkçe");
        assert!(e.comment.contains("Yalnızca: KDE"));
        assert!(e.comment.contains("Hariç: GNOME"));
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn user_override_shadows_system_entry() {
        let tmp = temp_dir("precedence");
        let sys_dir = tmp.join("etc-xdg");
        let user_dir = tmp.join("user-xdg");
        fs::create_dir_all(&sys_dir).unwrap();
        fs::create_dir_all(&user_dir).unwrap();
        let content = "[Desktop Entry]\nName=App\nType=Application\nExec=app\n";
        fs::write(sys_dir.join("app.desktop"), content).unwrap();
        fs::write(
            user_dir.join("app.desktop"),
            format!("{content}Hidden=true\n"),
        )
        .unwrap();
        let entries = list_xdg_autostart(Some(vec![sys_dir, user_dir.clone()]));
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].path, user_dir.join("app.desktop"));
        assert!(!entries[0].enabled);
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn set_xdg_enabled_writes_hidden_override() {
        let _lock = TEST_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let tmp = temp_dir("enabled");
        let home = tmp.join("home");
        let user_dir = home.join(".config").join("autostart");
        fs::create_dir_all(&user_dir).unwrap();
        let src = user_dir.join("test.desktop");
        fs::write(&src, "[Desktop Entry]\nName=Test\nExec=/usr/bin/test\n").unwrap();
        let _guard = EnvGuard::set(&[("HOME", home.to_string_lossy().to_string())]);

        let entry = parse_desktop(&src).unwrap();
        let target = set_xdg_enabled(&entry, false).unwrap();
        assert!(target.exists());
        assert_eq!(target, src);
        let text = fs::read_to_string(&target).unwrap();
        assert!(text.contains("Hidden=true"), "{text}");
        assert!(!parse_desktop(&target).unwrap().enabled);

        set_xdg_enabled(&entry, true).unwrap();
        let text = fs::read_to_string(&target).unwrap();
        assert!(text.contains("Hidden=false"));
        assert!(parse_desktop(&target).unwrap().enabled);
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn set_xdg_enabled_copies_system_entry_to_user_dir() {
        let _lock = TEST_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let tmp = temp_dir("copy");
        let home = tmp.join("home");
        let sys_dir = tmp.join("sys");
        fs::create_dir_all(&home).unwrap();
        fs::create_dir_all(&sys_dir).unwrap();
        let sys_file = sys_dir.join("app.desktop");
        fs::write(&sys_file, "[Desktop Entry]\nName=App\nExec=app\n").unwrap();
        let entry = parse_desktop(&sys_file).unwrap();
        let _guard = EnvGuard::set(&[("HOME", home.to_string_lossy().to_string())]);

        let target = set_xdg_enabled(&entry, false).unwrap();
        assert_eq!(target, home.join(".config/autostart/app.desktop"));
        let text = fs::read_to_string(&target).unwrap();
        assert!(text.contains("Name=App"));
        assert!(text.contains("Hidden=true"));
        // Sistem dosyası değişmemeli.
        assert!(!fs::read_to_string(&sys_file).unwrap().contains("Hidden="));

        assert!(remove_user_override(&entry));
        assert!(!target.exists());
        let _ = fs::remove_dir_all(&tmp);
    }
}
