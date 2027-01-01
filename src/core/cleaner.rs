use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::core::paths;

#[derive(Debug, Clone)]
pub struct CleanTarget {
    pub label: String,
    pub paths: Vec<PathBuf>,
    pub needs_root: bool,
    pub description: String,
    pub root_command: Option<Vec<String>>,
    pub root_op: Option<serde_json::Value>,
}

impl CleanTarget {
    pub fn size(&self) -> u64 {
        let mut total: u64 = 0;
        for p in &self.paths {
            if !path_exists(p) {
                continue;
            }
            if is_protected(p) {
                continue;
            }
            if let Ok(md) = fs::symlink_metadata(p) {
                if md.file_type().is_symlink() || md.file_type().is_file() {
                    total = total.saturating_add(md.len());
                } else if md.is_dir() {
                    total = total.saturating_add(dir_size(p));
                }
            }
        }
        total
    }

    pub fn clean(&self) -> (u64, Vec<String>) {
        let mut freed: u64 = 0;
        let mut errors: Vec<String> = Vec::new();
        for p in &self.paths {
            if !path_exists(p) {
                continue;
            }
            let md = match fs::symlink_metadata(p) {
                Ok(m) => m,
                Err(e) => {
                    errors.push(format!("{}: {}", p.display(), e));
                    continue;
                }
            };
            if md.file_type().is_symlink() || md.file_type().is_file() {
                let size = md.len();
                match fs::remove_file(p) {
                    Ok(_) => {
                        if !path_exists(p) {
                            freed = freed.saturating_add(size);
                        }
                    }
                    Err(e) => errors.push(format!("{}: {}", p.display(), e)),
                }
            } else if md.is_dir() {
                match fs::read_dir(p) {
                    Ok(rd) => {
                        for ent in rd.flatten() {
                            let entry = ent.path();
                            if is_protected(&entry) {
                                errors
                                    .push(format!("{}: korumalı dizin, atlandı", entry.display()));
                                continue;
                            }
                            match fs::symlink_metadata(&entry) {
                                Ok(emd) => {
                                    if emd.file_type().is_symlink() || emd.file_type().is_file() {
                                        let size = emd.len();
                                        match fs::remove_file(&entry) {
                                            Ok(_) => {
                                                if !path_exists(&entry) {
                                                    freed = freed.saturating_add(size);
                                                }
                                            }
                                            Err(e) => {
                                                errors.push(format!("{}: {}", entry.display(), e))
                                            }
                                        }
                                    } else if emd.is_dir() {
                                        let size = dir_size(&entry);
                                        match fs::remove_dir_all(&entry) {
                                            Ok(_) => {
                                                if !entry.exists() {
                                                    freed = freed.saturating_add(size);
                                                }
                                            }
                                            Err(e) => {
                                                errors.push(format!("{}: {}", entry.display(), e))
                                            }
                                        }
                                    }
                                }
                                Err(e) => errors.push(format!("{}: {}", entry.display(), e)),
                            }
                        }
                    }
                    Err(e) => errors.push(format!("{}: {}", p.display(), e)),
                }
            }
        }
        (freed, errors)
    }
}

fn path_exists(p: &Path) -> bool {
    fs::symlink_metadata(p).is_ok()
}

fn protected_prefixes() -> Vec<PathBuf> {
    let home = paths::home_dir();
    vec![
        home.join(".config"),
        home.join(".ssh"),
        home.join(".gnupg"),
        home.join(".pki"),
        home.join(".local/share/keyrings"),
        home.join(".mozilla"),
        home.join(".steam/userdata"),
        home.join(".local/share/Steam/userdata"),
    ]
}

/// Python `Path.resolve()` (strict=False) davranışına yakın çözümleme:
/// sembolik bağlantıları ve mevcut üst dizinleri çözer; var olmayan son
/// bileşenleri sözcüksel olarak ekler.
fn resolve_non_strict(path: &Path) -> PathBuf {
    if let Ok(p) = path.canonicalize() {
        return p;
    }
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("/"))
            .join(path)
    };
    let mut existing = abs.clone();
    let mut tail: Vec<OsString> = Vec::new();
    loop {
        if let Ok(real) = existing.canonicalize() {
            let mut out = real;
            for comp in tail.iter().rev() {
                if comp == ".." {
                    out.pop();
                } else if comp != "." {
                    out.push(comp);
                }
            }
            return out;
        }
        match (existing.file_name(), existing.parent()) {
            (Some(name), Some(parent)) => {
                tail.push(name.to_os_string());
                existing = parent.to_path_buf();
            }
            _ => break,
        }
    }
    abs
}

pub fn is_protected(path: &Path) -> bool {
    let real = resolve_non_strict(path);
    for pref in protected_prefixes() {
        let pref_real = pref.canonicalize().unwrap_or(pref);
        if real.starts_with(&pref_real) {
            return true;
        }
    }
    false
}

fn dir_size(path: &Path) -> u64 {
    let mut total: u64 = 0;
    let mut stack = vec![path.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let rd = match fs::read_dir(&dir) {
            Ok(r) => r,
            Err(_) => continue,
        };
        for ent in rd.flatten() {
            let p = ent.path();
            if let Ok(md) = fs::symlink_metadata(&p) {
                if md.file_type().is_symlink() || md.file_type().is_file() {
                    total = total.saturating_add(md.len());
                } else if md.is_dir() {
                    stack.push(p);
                }
            }
        }
    }
    total
}

pub fn default_targets() -> Vec<CleanTarget> {
    let home = paths::home_dir();
    let cache = paths::cache_home();
    vec![
        CleanTarget {
            label: "Kullanıcı önbelleği (~/.cache)".into(),
            paths: vec![cache.clone()],
            needs_root: false,
            description: "Uygulama önbellek dosyaları. Güvenle silinebilir.".into(),
            root_command: None,
            root_op: None,
        },
        CleanTarget {
            label: "Çöp kutusu".into(),
            paths: vec![home.join(".local/share/Trash/files"), home.join(".local/share/Trash/info")],
            needs_root: false,
            description: "Çöp kutusundaki dosyalar.".into(),
            root_command: None,
            root_op: None,
        },
        CleanTarget {
            label: "Thumbnail önbelleği".into(),
            paths: vec![cache.join("thumbnails")],
            needs_root: false,
            description: "Resim küçük görsel önbellekleri.".into(),
            root_command: None,
            root_op: None,
        },
        CleanTarget {
            label: "Tarayıcı önbelleği (Firefox/Chromium)".into(),
            paths: vec![
                home.join(".cache/mozilla"),
                home.join(".cache/google-chrome"),
                home.join(".cache/chromium"),
                home.join(".cache/BraveSoftware"),
            ],
            needs_root: false,
            description: "Tarayıcılara ait disk önbellekleri.".into(),
            root_command: None,
            root_op: None,
        },
        CleanTarget {
            label: "Geçici dosyalar (/tmp)".into(),
            paths: vec![PathBuf::from("/tmp")],
            needs_root: true,
            description: "Sistem geçici klasörü. Açık uygulamalar etkilenebilir. Sadece 1 günden eski dosyalar silinir; aktif dosyalar korunur.".into(),
            root_command: Some(vec![
                "sudo".into(),"find".into(),"/tmp".into(),"-mindepth".into(),"1".into(),
                "-mtime".into(),"+1".into(),"-not".into(),"-path".into(),"/tmp/.X11-unix/*".into(),
                "-not".into(),"-path".into(),"/tmp/.ICE-unix/*".into(),"-delete".into(),
            ]),
            root_op: Some(serde_json::json!({"op":"clean_tmp"})),
        },
        CleanTarget {
            label: "Sistem logları (journalctl)".into(),
            paths: vec![PathBuf::from("/var/log/journal")],
            needs_root: true,
            description: "Sistem günlükleri. journalctl --vacuum kullanır.".into(),
            root_command: Some(vec!["sudo".into(),"journalctl".into(),"--vacuum-time=7d".into()]),
            root_op: Some(serde_json::json!({"op":"journal_vacuum","days":7})),
        },
        CleanTarget {
            label: "Paket yöneticisi önbelleği".into(),
            paths: vec![
                PathBuf::from("/var/cache/pacman/pkg"),
                PathBuf::from("/var/cache/apt/archives"),
                PathBuf::from("/var/cache/dnf"),
                PathBuf::from("/var/cache/zypp"),
            ],
            needs_root: true,
            description: "Paket yöneticisinin indirme önbelleği.".into(),
            root_op: Some(serde_json::json!({"op":"clean_dir","paths":[
                "/var/cache/pacman/pkg","/var/cache/apt/archives","/var/cache/dnf","/var/cache/zypp"
            ]})),
            root_command: None,
        },
        // --- Oyun cache hedefleri ---
        CleanTarget {
            label: "Mesa shader cache".into(),
            paths: vec![cache.join("mesa_shader_cache"), cache.join("mesa_shader_cache_db")],
            needs_root: false,
            description: "Mesa (AMD/Intel) Vulkan/GL shader önbelleği. Silinince ilk açılışta yeniden derlenir.".into(),
            root_command: None, root_op: None,
        },
        CleanTarget {
            label: "NVIDIA shader cache".into(),
            paths: vec![home.join(".nv/GLCache"), home.join(".nv/ComputeCache"), cache.join("nvidia")],
            needs_root: false,
            description: "NVIDIA GL/CUDA shader önbelleği. Eski sürücüden kalanlar problem yapabilir.".into(),
            root_command: None, root_op: None,
        },
        CleanTarget {
            label: "Steam shader cache".into(),
            paths: vec![home.join(".steam/steam/steamapps/shadercache"), home.join(".local/share/Steam/steamapps/shadercache")],
            needs_root: false,
            description: "Steam'in oyun başına Vulkan pipeline cache'i. Büyür; problem yaratırsa silin.".into(),
            root_command: None, root_op: None,
        },
        CleanTarget {
            label: "DXVK / VKD3D shader cache".into(),
            paths: vec![cache.join("dxvk-cache"), cache.join("vkd3d-proton")],
            needs_root: false,
            description: "Wine/Proton DirectX→Vulkan çevirici shader cache'i.".into(),
            root_command: None, root_op: None,
        },
        CleanTarget {
            label: "Discord cache".into(),
            paths: vec![home.join(".config/discord/Cache"), home.join(".config/discord/Code Cache"), home.join(".config/discord/GPUCache")],
            needs_root: false,
            description: "Discord uygulamasının disk önbelleği.".into(),
            root_command: None, root_op: None,
        },
        CleanTarget {
            label: "Lutris / Heroic / Bottles cache".into(),
            paths: vec![cache.join("lutris"), cache.join("heroic"), cache.join("bottles")],
            needs_root: false,
            description: "Oyun launcher'larının önbellekleri.".into(),
            root_command: None, root_op: None,
        },
    ]
}

pub fn vacuum_journal(days: u32) -> Result<String, String> {
    let out = Command::new("sudo")
        .args(["journalctl", &format!("--vacuum-time={}d", days)])
        .output()
        .map_err(|e| e.to_string())?;
    let mut s = String::from_utf8_lossy(&out.stdout).to_string();
    s.push_str(&String::from_utf8_lossy(&out.stderr));
    if out.status.success() {
        Ok(s)
    } else {
        Err(s)
    }
}

pub fn human_size(n: u64) -> String {
    let mut v = n as f64;
    for unit in ["B", "KB", "MB", "GB", "TB"] {
        if v < 1024.0 {
            return format!("{:.1} {}", v, unit);
        }
        v /= 1024.0;
    }
    format!("{:.1} PB", v)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::{EnvGuard, TEST_ENV_LOCK};
    use std::os::unix::fs::symlink;

    fn temp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "abrek-cleaner-test-{}-{}-{}",
            label,
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn target(paths: Vec<PathBuf>) -> CleanTarget {
        CleanTarget {
            label: "test".into(),
            paths,
            needs_root: false,
            description: String::new(),
            root_command: None,
            root_op: None,
        }
    }

    #[test]
    fn freed_matches_actual_deletion() {
        let tmp = temp_dir("freed");
        let root = tmp.join("cache");
        fs::create_dir_all(root.join("sub")).unwrap();
        fs::write(root.join("a.bin"), vec![b'x'; 1000]).unwrap();
        fs::write(root.join("sub").join("b.bin"), vec![b'y'; 500]).unwrap();
        let t = target(vec![root.clone()]);
        let (freed, errors) = t.clean();
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(freed, 1500);
        assert!(root.exists(), "klasörün kendisi silinmemeli");
        assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn clean_keeps_dir_on_partial() {
        let tmp = temp_dir("partial");
        let root = tmp.join("cache");
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("a"), vec![b'x'; 10]).unwrap();
        let (freed, errors) = target(vec![root.clone()]).clean();
        assert!(errors.is_empty());
        assert_eq!(freed, 10);
        assert!(root.exists());
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn symlink_not_followed() {
        let tmp = temp_dir("symlink");
        let outside = tmp.join("outside.bin");
        fs::write(&outside, vec![b'z'; 2000]).unwrap();
        let root = tmp.join("cache");
        fs::create_dir_all(&root).unwrap();
        let link = root.join("link.bin");
        symlink(&outside, &link).unwrap();
        let (freed, errors) = target(vec![root.clone()]).clean();
        assert!(errors.is_empty(), "{errors:?}");
        assert!(outside.exists(), "hedef korunmalı");
        assert!(fs::symlink_metadata(&link).is_err(), "bağlantı silinmeli");
        assert!(freed < 100, "yalnızca bağlantı boyutu sayılmalı: {freed}");
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn broken_symlink_no_error() {
        let tmp = temp_dir("broken");
        let root = tmp.join("cache");
        fs::create_dir_all(&root).unwrap();
        let link = root.join("broken");
        symlink(tmp.join("nonexistent"), &link).unwrap();
        let (_freed, errors) = target(vec![root.clone()]).clean();
        assert!(
            errors.is_empty(),
            "kırık bağlantı hata üretmemeli: {errors:?}"
        );
        assert!(fs::symlink_metadata(&link).is_err());
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn size_uses_lstat() {
        let tmp = temp_dir("lstat");
        let outside = tmp.join("big.bin");
        fs::write(&outside, vec![b'z'; 5000]).unwrap();
        let root = tmp.join("cache");
        fs::create_dir_all(&root).unwrap();
        symlink(&outside, root.join("link")).unwrap();
        let t = target(vec![root]);
        assert!(
            t.size() < 1000,
            "hedef dosya boyutu sayılmamalı: {}",
            t.size()
        );
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn tmp_target_has_root_command_and_op() {
        let targets = default_targets();
        let tmp_targets: Vec<&CleanTarget> = targets
            .iter()
            .filter(|t| {
                t.label.contains("Geçici") || t.paths.iter().any(|p| p == Path::new("/tmp"))
            })
            .collect();
        assert!(!tmp_targets.is_empty());
        for t in tmp_targets {
            let cmd = t.root_command.as_ref().expect("root_command olmalı");
            assert!(cmd.iter().any(|a| a == "find"), "{cmd:?}");
            assert_eq!(t.root_op.as_ref().unwrap()["op"], "clean_tmp");
            assert!(t.needs_root);
        }
    }

    #[test]
    fn human_size_formats_units() {
        assert_eq!(human_size(0), "0.0 B");
        assert_eq!(human_size(1024), "1.0 KB");
        assert_eq!(human_size(1024 * 1024), "1.0 MB");
        assert_eq!(human_size(1024 * 1024 * 1024), "1.0 GB");
    }

    #[test]
    fn protected_prefixes_are_skipped() {
        let _lock = TEST_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let tmp = temp_dir("protected");
        let home = tmp.join("home");
        fs::create_dir_all(&home).unwrap();
        let _guard = EnvGuard::set(&[("HOME", home.to_string_lossy().to_string())]);

        assert!(is_protected(&home.join(".config").join("test")));
        assert!(is_protected(&home.join(".config").join("abrek")));
        assert!(is_protected(&home.join(".ssh").join("id_rsa")));
        assert!(is_protected(
            &home.join(".local/share/keyrings/login.keyring")
        ));
        assert!(!is_protected(
            &home.join(".cache").join("mesa_shader_cache")
        ));
        assert!(!is_protected(Path::new("/tmp/test.txt")));
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn symlink_into_protected_dir_is_skipped() {
        let _lock = TEST_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let tmp = temp_dir("protected-link");
        let home = tmp.join("home");
        fs::create_dir_all(home.join(".config")).unwrap();
        let cfg_file = home.join(".config").join("secret");
        fs::write(&cfg_file, b"secret").unwrap();
        let _guard = EnvGuard::set(&[("HOME", home.to_string_lossy().to_string())]);
        let root = tmp.join("cache");
        fs::create_dir_all(&root).unwrap();
        let link = root.join("sneaky");
        symlink(&cfg_file, &link).unwrap();
        let (freed, errors) = target(vec![root]).clean();
        assert_eq!(freed, 0);
        assert!(cfg_file.exists());
        assert!(link.exists());
        assert_eq!(errors.len(), 1);
        assert!(errors[0].contains("korumalı"));
        let _ = fs::remove_dir_all(&tmp);
    }
}
