use crate::core::privops::PrivCommand;
use std::process::Command;

#[derive(Debug, Clone)]
pub struct ServiceDef {
    pub id: String,
    pub name: String,
    pub description: String,
    pub units: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct ServiceStatus {
    pub def: ServiceDef,
    pub active: bool,
    pub enabled: bool,
    pub available: bool,
    pub detail: String,
}

pub fn service_defs() -> Vec<ServiceDef> {
    vec![
        ServiceDef { id:"cups".into(), name:"Yazdırma servisleri (CUPS)".into(), description:"Yazıcı kullanmıyorsanız CUPS servisini ve soketlerini kapatır; arka plan yazdırma taraması durur. Yazdırma gerekince tekrar açılabilir.".into(), units: vec!["cups.service".into(),"cups.socket".into(),"cups.path".into()] },
        ServiceDef { id:"avahi".into(), name:"Yerel ağ keşfi (Avahi/mDNS)".into(), description:"Chromecast/AirPlay, ağ yazıcıları ve yerel cihaz keşfini durdurur. Bu özellikleri kullanmıyorsanız oyun için kapatabilirsiniz.".into(), units: vec!["avahi-daemon.service".into(),"avahi-daemon.socket".into()] },
        ServiceDef { id:"bluetooth".into(), name:"Bluetooth servisi".into(), description:"Bluetooth oyun kolu veya kulaklık kullanıyorsanız kapatmayın; kapatınca Bluetooth bağlantıları kesilir.".into(), units: vec!["bluetooth.service".into()] },
        ServiceDef { id:"modemmanager".into(), name:"Mobil geniş bant (ModemManager)".into(), description:"SIM/modem kullanmıyorsanız arka plandaki modem yöneticisini kapatır.".into(), units: vec!["ModemManager.service".into()] },
        ServiceDef { id:"packagekit".into(), name:"Paket güncelleme arka planı (PackageKit)".into(), description:"Arka plandaki paket taraması/güncelleme bildirimlerini durdurur; elle paket güncellemeyi etkilemez.".into(), units: vec!["packagekit.service".into()] },
        ServiceDef { id:"snapd".into(), name:"Snap arka plan servisi".into(), description:"Snap uygulamaları kullanmıyorsanız snapd servisini ve soketini kapatır. Snap uygulamaları kullanıyorsanız açık bırakın.".into(), units: vec!["snapd.service".into(),"snapd.socket".into()] },
    ]
}

fn is_active(unit: &str) -> bool {
    Command::new("systemctl")
        .args(["is-active", "--quiet", unit])
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}
fn is_enabled(unit: &str) -> bool {
    // enabled, enabled-runtime, static, alias count as enabled-ish
    Command::new("systemctl")
        .args(["is-enabled", "--quiet", unit])
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}
fn unit_exists(unit: &str) -> bool {
    let out = Command::new("systemctl")
        .args(["list-unit-files", unit, "--no-legend", "--no-pager"])
        .output();
    match out {
        Ok(o) => !String::from_utf8_lossy(&o.stdout).trim().is_empty(),
        Err(_) => false,
    }
}

pub fn get_statuses() -> Vec<ServiceStatus> {
    service_defs()
        .into_iter()
        .map(|def| {
            let available = def.units.iter().any(|u| unit_exists(u));
            let active = def.units.iter().any(|u| is_active(u));
            let enabled = def.units.iter().any(|u| is_enabled(u));
            let detail = if active {
                "● Çalışıyor".into()
            } else if enabled {
                "○ Beklemede (açılışta başlar)".into()
            } else {
                "○ Kapalı".into()
            };
            ServiceStatus {
                def,
                active,
                enabled,
                available,
                detail,
            }
        })
        .collect()
}

pub fn disable_command(def: &ServiceDef) -> PrivCommand {
    let mut argv = vec![
        "sudo".into(),
        "systemctl".into(),
        "disable".into(),
        "--now".into(),
    ];
    argv.extend(def.units.clone());
    let ops = def
        .units
        .iter()
        .map(|u| serde_json::json!({"op":"service","unit":u,"action":"disable","now":true}))
        .collect();
    PrivCommand::new(argv, ops)
}
pub fn enable_command(def: &ServiceDef) -> PrivCommand {
    let mut argv = vec![
        "sudo".into(),
        "systemctl".into(),
        "enable".into(),
        "--now".into(),
    ];
    argv.extend(def.units.clone());
    let ops = def
        .units
        .iter()
        .map(|u| serde_json::json!({"op":"service","unit":u,"action":"enable","now":true}))
        .collect();
    PrivCommand::new(argv, ops)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn service_defs_are_unique_and_complete() {
        let defs = service_defs();
        assert_eq!(defs.len(), 6);
        let mut ids: Vec<&str> = defs.iter().map(|d| d.id.as_str()).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), defs.len());
        for d in &defs {
            assert!(!d.name.is_empty());
            assert!(!d.description.is_empty());
            assert!(!d.units.is_empty());
            for u in &d.units {
                assert!(
                    u.ends_with(".service") || u.ends_with(".socket") || u.ends_with(".path"),
                    "{u}"
                );
            }
        }
    }

    #[test]
    fn disable_and_enable_commands_map_all_units_to_ops() {
        let def = service_defs().into_iter().find(|d| d.id == "cups").unwrap();
        let dis = disable_command(&def);
        assert_eq!(&dis.argv[..4], &["sudo", "systemctl", "disable", "--now"]);
        assert_eq!(dis.argv.len(), 4 + def.units.len());
        assert_eq!(dis.ops.len(), def.units.len());
        for (op, unit) in dis.ops.iter().zip(&def.units) {
            assert_eq!(op["op"], "service");
            assert_eq!(op["unit"], unit.as_str());
            assert_eq!(op["action"], "disable");
            assert_eq!(op["now"], true);
        }

        let en = enable_command(&def);
        assert_eq!(&en.argv[..4], &["sudo", "systemctl", "enable", "--now"]);
        assert_eq!(en.ops.len(), def.units.len());
        for (op, unit) in en.ops.iter().zip(&def.units) {
            assert_eq!(op["unit"], unit.as_str());
            assert_eq!(op["action"], "enable");
        }
    }
}
