use crate::core::gameopt::{self, Status};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

fn config_dir() -> PathBuf {
    super::paths::config_dir()
}
pub fn profiles_file() -> PathBuf {
    config_dir().join("profiles.json")
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Profile {
    pub name: String,
    #[serde(default)]
    pub governor: String,
    #[serde(default)]
    pub epp: String,
    #[serde(default)]
    pub power_profile: String,
    #[serde(default)]
    pub swappiness: Option<i32>,
    #[serde(default)]
    pub thp: String,
    #[serde(default)]
    pub amd_gpu_level: String,
    #[serde(default)]
    pub x3d_mode: String,
    #[serde(default)]
    pub bbr: bool,
}

impl Profile {
    pub fn commands_labeled(&self) -> Vec<(String, crate::core::privops::PrivCommand)> {
        let mut out = Vec::new();
        if !self.governor.is_empty() {
            out.push((
                "CPU governor".into(),
                gameopt::cmd_set_governor(&self.governor),
            ));
        }
        if !self.epp.is_empty() {
            out.push(("AMD EPP".into(), gameopt::cmd_set_epp(&self.epp)));
        }
        if !self.power_profile.is_empty() {
            out.push((
                "Güç profili (PPD)".into(),
                gameopt::cmd_power_profile(&self.power_profile),
            ));
        }
        if let Some(sw) = self.swappiness {
            out.push(("Swappiness".into(), gameopt::cmd_set_swappiness(sw, true)));
        }
        if !self.thp.is_empty() {
            out.push((
                "Transparent Hugepage".into(),
                gameopt::cmd_set_thp(&self.thp),
            ));
        }
        if !self.amd_gpu_level.is_empty() {
            out.push((
                "AMD GPU performans seviyesi".into(),
                gameopt::cmd_amd_gpu_perf_level(&self.amd_gpu_level),
            ));
        }
        if !self.x3d_mode.is_empty() {
            out.push((
                "AMD 3D V-Cache".into(),
                gameopt::cmd_amd_x3d_mode(&self.x3d_mode, ""),
            ));
        }
        if self.bbr {
            out.push(("TCP BBR + fq qdisc".into(), gameopt::cmd_enable_bbr(true)));
        }
        out
    }
    pub fn commands(&self) -> Vec<crate::core::privops::PrivCommand> {
        self.commands_labeled()
            .into_iter()
            .map(|(_, c)| c)
            .collect()
    }
}

pub fn capture_from_status(st: &Status) -> Profile {
    Profile {
        name: String::new(),
        governor: st.cpu_governor.clone(),
        epp: st.epp.clone(),
        power_profile: st.power_profile.clone(),
        swappiness: Some(st.swappiness),
        thp: st.thp.clone(),
        amd_gpu_level: st.amd_gpu_level.clone(),
        x3d_mode: st.amd_x3d_mode.clone(),
        bbr: st.tcp_cc == "bbr" || st.tcp_cc == "bbr3",
    }
}

pub fn load_all() -> std::collections::BTreeMap<String, Profile> {
    let mut out = std::collections::BTreeMap::new();
    let text = match fs::read_to_string(profiles_file()) {
        Ok(t) => t,
        Err(_) => return out,
    };
    let data: serde_json::Value = match serde_json::from_str(&text) {
        Ok(v) => v,
        Err(_) => return out,
    };
    let obj = match data.as_object() {
        Some(o) => o,
        None => return out,
    };
    for (name, d) in obj {
        if let Ok(mut p) = serde_json::from_value::<Profile>(d.clone()) {
            p.name = name.clone();
            out.insert(name.clone(), p);
        } else if let Some(m) = d.as_object() {
            let get = |k: &str| m.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
            let p = Profile {
                name: name.clone(),
                governor: get("governor"),
                epp: get("epp"),
                power_profile: get("power_profile"),
                swappiness: m
                    .get("swappiness")
                    .and_then(|v| v.as_i64())
                    .map(|x| x as i32),
                thp: get("thp"),
                amd_gpu_level: get("amd_gpu_level"),
                x3d_mode: get("x3d_mode"),
                bbr: m.get("bbr").and_then(|v| v.as_bool()).unwrap_or(false),
            };
            out.insert(name.clone(), p);
        }
    }
    out
}

pub fn save_all(profiles: &std::collections::BTreeMap<String, Profile>) -> Result<(), String> {
    fs::create_dir_all(config_dir()).map_err(|e| e.to_string())?;
    let mut root = serde_json::Map::new();
    for (n, p) in profiles {
        let mut m = serde_json::Map::new();
        m.insert("governor".into(), serde_json::json!(p.governor));
        m.insert("epp".into(), serde_json::json!(p.epp));
        m.insert("power_profile".into(), serde_json::json!(p.power_profile));
        m.insert("swappiness".into(), serde_json::json!(p.swappiness));
        m.insert("thp".into(), serde_json::json!(p.thp));
        m.insert("amd_gpu_level".into(), serde_json::json!(p.amd_gpu_level));
        m.insert("x3d_mode".into(), serde_json::json!(p.x3d_mode));
        m.insert("bbr".into(), serde_json::json!(p.bbr));
        root.insert(n.clone(), serde_json::Value::Object(m));
    }
    let path = profiles_file();
    let tmp = path.with_extension("json.tmp");
    let data = serde_json::to_string_pretty(&serde_json::Value::Object(root))
        .map_err(|e| e.to_string())?;
    fs::write(&tmp, data).map_err(|e| e.to_string())?;
    fs::rename(&tmp, &path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        e.to_string()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::{EnvGuard, TEST_ENV_LOCK};
    use std::collections::BTreeMap;

    fn temp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "abrek-profiles-test-{}-{}-{}",
            label,
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn capture_and_commands() {
        let st = Status {
            cpu_governor: "performance".into(),
            epp: "performance".into(),
            power_profile: "performance".into(),
            swappiness: 10,
            thp: "madvise".into(),
            amd_x3d_mode: "cache".into(),
            tcp_cc: "bbr".into(),
            ..Default::default()
        };
        let p = Profile {
            name: "test".into(),
            ..capture_from_status(&st)
        };
        assert_eq!(p.governor, "performance");
        assert_eq!(p.swappiness, Some(10));
        assert!(p.bbr);
        assert_eq!(p.x3d_mode, "cache");
        let cmds = p.commands();
        assert!(!cmds.is_empty());
        let joined: String = cmds
            .iter()
            .map(|c| c.argv.join(" "))
            .collect::<Vec<_>>()
            .join(" ");
        assert!(joined.contains("frequency-set"), "{joined}");
        assert!(joined.contains("tcp_congestion_control"), "{joined}");
    }

    #[test]
    fn full_profile_has_eight_commands() {
        let p = Profile {
            name: "x".into(),
            governor: "performance".into(),
            epp: "performance".into(),
            power_profile: "balanced".into(),
            swappiness: Some(10),
            thp: "madvise".into(),
            amd_gpu_level: "high".into(),
            x3d_mode: "cache".into(),
            bbr: true,
        };
        let labeled = p.commands_labeled();
        assert_eq!(labeled.len(), 8);
        assert_eq!(p.commands().len(), 8);
        let labels: Vec<&str> = labeled.iter().map(|(l, _)| l.as_str()).collect();
        assert_eq!(labels[0], "CPU governor");
        assert_eq!(labels[7], "TCP BBR + fq qdisc");
    }

    #[test]
    fn save_load_roundtrip_and_corrupt_file() {
        let _lock = TEST_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let tmp = temp_dir("roundtrip");
        let _guard = EnvGuard::set(&[(
            "ABREK_CONFIG_DIR",
            tmp.join("config").to_string_lossy().to_string(),
        )]);
        assert_eq!(profiles_file(), tmp.join("config").join("profiles.json"));

        let p = Profile {
            name: "x".into(),
            governor: "performance".into(),
            bbr: true,
            ..Default::default()
        };
        let mut map = BTreeMap::new();
        map.insert("x".to_string(), p);
        save_all(&map).unwrap();

        let loaded = load_all();
        assert!(loaded.contains_key("x"));
        assert_eq!(loaded["x"].name, "x");
        assert_eq!(loaded["x"].governor, "performance");
        assert!(loaded["x"].bbr);
        assert_eq!(loaded["x"].swappiness, None);

        // Bozuk dosya panik üretmeden boş harita döner.
        fs::write(profiles_file(), "not json {{{").unwrap();
        assert!(load_all().is_empty());

        // Bilinmeyen alanlar yok sayılır; eksik/bozuk alanlar tolere edilir.
        fs::write(
            profiles_file(),
            r#"{"y": {"governor": 5, "unknown": true}, "z": {"governor": "powersave"}}"#,
        )
        .unwrap();
        let loaded = load_all();
        assert_eq!(loaded["y"].governor, "");
        assert_eq!(loaded["y"].name, "y");
        assert_eq!(loaded["z"].governor, "powersave");
        let _ = fs::remove_dir_all(&tmp);
    }
}
