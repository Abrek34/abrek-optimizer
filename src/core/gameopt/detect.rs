//! Sistem durumu tespiti (read-only).
//!
//! Pahalı sorgular (paketler, lspci, systemctl, kwinrc) için kısa TTL'li
//! önbellek kullanılır. `clear_status_cache` uygulama sonrası / elle
//! yenilemede çağrılır.

use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use super::helpers::{has, pkg_installed, ppd_available_profiles, read, run};
use super::models::{GpuDevice, Status};

const CACHE_TTL_STATIC: Duration = Duration::from_secs(120);
const CACHE_TTL_SERVICE: Duration = Duration::from_secs(5);
const CACHE_TTL_PIPEWIRE: Duration = Duration::from_secs(10);

#[derive(Clone)]
enum CacheValue {
    Bool(bool),
    Str(String),
    StrVec(Vec<String>),
    Gpus(Vec<GpuDevice>),
}

type CacheMap = HashMap<String, (Instant, CacheValue)>;

fn cache() -> &'static Mutex<CacheMap> {
    static CACHE: OnceLock<Mutex<CacheMap>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn cache_get(key: &str) -> Option<CacheValue> {
    let now = Instant::now();
    let mut map = cache().lock().unwrap_or_else(|e| e.into_inner());
    if let Some((expires, value)) = map.get(key) {
        if *expires > now {
            return Some(value.clone());
        }
        map.remove(key);
    }
    None
}

fn cache_put(key: &str, ttl: Duration, value: CacheValue) {
    let mut map = cache().lock().unwrap_or_else(|e| e.into_inner());
    map.insert(key.to_string(), (Instant::now() + ttl, value));
}

/// Durum tespiti önbelleğini temizler (işlem sonrası taze okuma için).
pub fn clear_status_cache(_include_hardware: bool) {
    cache().lock().unwrap_or_else(|e| e.into_inner()).clear();
}

fn cached_bool(key: String, ttl: Duration, f: impl FnOnce() -> bool) -> bool {
    if let Some(CacheValue::Bool(v)) = cache_get(&key) {
        return v;
    }
    let v = f();
    cache_put(&key, ttl, CacheValue::Bool(v));
    v
}

fn cached_str(key: String, ttl: Duration, f: impl FnOnce() -> String) -> String {
    if let Some(CacheValue::Str(v)) = cache_get(&key) {
        return v;
    }
    let v = f();
    cache_put(&key, ttl, CacheValue::Str(v.clone()));
    v
}

fn cached_str_vec(key: String, ttl: Duration, f: impl FnOnce() -> Vec<String>) -> Vec<String> {
    if let Some(CacheValue::StrVec(v)) = cache_get(&key) {
        return v;
    }
    let v = f();
    cache_put(&key, ttl, CacheValue::StrVec(v.clone()));
    v
}

fn cached_gpus(f: impl FnOnce() -> Vec<GpuDevice>) -> Vec<GpuDevice> {
    if let Some(CacheValue::Gpus(v)) = cache_get("gpu_devices") {
        return v;
    }
    let v = f();
    cache_put("gpu_devices", CACHE_TTL_STATIC, CacheValue::Gpus(v.clone()));
    v
}

fn has_cached(name: &str) -> bool {
    cached_bool(format!("bin:{}", name), CACHE_TTL_STATIC, || has(name))
}

fn pkg_cached(name: &str) -> bool {
    cached_bool(format!("pkg:{}", name), CACHE_TTL_STATIC, || {
        pkg_installed(name)
    })
}

fn ppd_profiles_cached() -> Vec<String> {
    cached_str_vec("ppd_profiles".to_string(), CACHE_TTL_STATIC, || {
        ppd_available_profiles()
    })
}

fn detect_cpu() -> (String, String, String) {
    let mut vendor = String::new();
    let mut model = String::new();
    if let Ok(txt) = fs::read_to_string("/proc/cpuinfo") {
        for line in txt.lines() {
            if line.starts_with("vendor_id") && vendor.is_empty() {
                vendor = line
                    .split_once(':')
                    .map(|(_, v)| v.trim().to_string())
                    .unwrap_or_default();
            } else if line.starts_with("model name") && model.is_empty() {
                model = line
                    .split_once(':')
                    .map(|(_, v)| v.trim().to_string())
                    .unwrap_or_default();
            }
            if !vendor.is_empty() && !model.is_empty() {
                break;
            }
        }
    }
    let driver = read("/sys/devices/system/cpu/cpu0/cpufreq/scaling_driver");
    (vendor, model, driver)
}

fn detect_gpu_devices_uncached() -> Vec<GpuDevice> {
    let out = run(&["lspci", "-mm"]);
    let ati_re = regex::Regex::new(r"\bati\b").ok();
    let mut candidates: Vec<(i32, usize, String, String, String, String)> = Vec::new();
    for (idx, line) in out.lines().enumerate() {
        // lspci -mm: slot "Sınıf" "Üretici" "Aygıt" ...
        let fields: Vec<&str> = line.split('"').skip(1).step_by(2).collect();
        if fields.len() < 3 {
            continue;
        }
        let cls_raw = fields[0].to_string();
        let vendor_raw = fields[1];
        let device = fields[2].to_string();
        let cls = cls_raw.to_lowercase();
        let priority = if cls.contains("vga") {
            0
        } else if cls.contains("3d controller") {
            1
        } else if cls.contains("display controller") {
            2
        } else {
            continue;
        };
        let vf = vendor_raw.to_lowercase();
        let vendor = if vf.contains("nvidia") {
            "NVIDIA".to_string()
        } else if vf.contains("intel") {
            "Intel".to_string()
        } else if vf.contains("amd")
            || vf.contains("advanced micro devices")
            || ati_re.as_ref().is_some_and(|re| re.is_match(&vf))
        {
            "AMD".to_string()
        } else {
            String::new()
        };
        let slot = line.split_whitespace().next().unwrap_or("").to_string();
        candidates.push((priority, idx, slot, vendor, device, cls_raw));
    }
    candidates.sort_by_key(|c| (c.0, c.1));
    let mut devices = Vec::new();
    for (_prio, _idx, slot, vendor, model, cls_raw) in candidates {
        let role = if devices.is_empty() {
            "primary"
        } else {
            "secondary"
        }
        .to_string();
        // sysfs üzerinden drm kartı ve kontrol yolunu bul
        let mut drm_card = String::new();
        let mut control_path = String::new();
        let mut performance_level = String::new();
        if let Ok(cards) = fs::read_dir("/sys/class/drm") {
            let mut card_entries: Vec<_> = cards.flatten().collect();
            card_entries.sort_by_key(|e| e.file_name());
            for card in card_entries {
                let cname = card.file_name().to_string_lossy().to_string();
                if !cname.starts_with("card")
                    || !cname[4..].chars().all(|c| c.is_ascii_digit())
                    || cname.len() <= 4
                {
                    continue;
                }
                let dev = card.path().join("device");
                let resolved = fs::canonicalize(&dev).unwrap_or(dev.clone());
                let pci = resolved
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_string();
                let normalized = if slot.matches(':').count() >= 2 {
                    slot.clone()
                } else {
                    format!("0000:{}", slot)
                };
                if pci == slot || pci == normalized || pci.ends_with(&format!(":{}", slot)) {
                    drm_card = cname;
                    let ctrl = dev.join("power_dpm_force_performance_level");
                    if ctrl.exists() {
                        control_path = ctrl.to_string_lossy().to_string();
                        performance_level = fs::read_to_string(&ctrl)
                            .unwrap_or_default()
                            .trim()
                            .to_string();
                    }
                    break;
                }
            }
        }
        devices.push(GpuDevice {
            vendor,
            model,
            role,
            pci_class: cls_raw,
            pci_slot: slot,
            drm_card,
            control_path,
            performance_level,
        });
    }
    devices
}

pub fn detect_gpu_devices() -> Vec<GpuDevice> {
    cached_gpus(detect_gpu_devices_uncached)
}

fn systemctl_state_uncached(unit: &str) -> String {
    let out = std::process::Command::new("systemctl")
        .args(["is-active", unit])
        .env("LC_ALL", "C")
        .output();
    match out {
        Ok(o) => {
            let s = String::from_utf8_lossy(&o.stdout).trim().to_string();
            if s.is_empty() {
                "missing".into()
            } else {
                s
            }
        }
        Err(_) => "missing".into(),
    }
}

fn systemctl_state(unit: &str) -> String {
    cached_str(format!("systemctl:{}", unit), CACHE_TTL_SERVICE, || {
        systemctl_state_uncached(unit)
    })
}

fn scx_running() -> String {
    let cur = read("/sys/kernel/sched_ext/root/ops");
    if !cur.is_empty() {
        return cur;
    }
    for name in [
        "scx_bpfland",
        "scx_lavd",
        "scx_rusty",
        "scx_rustland",
        "scx_simple",
        "scx_flash",
    ] {
        if std::process::Command::new("pgrep")
            .args(["-x", name])
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
        {
            return name.into();
        }
    }
    String::new()
}

fn detect_amd_gpu_level() -> String {
    if let Ok(paths) = fs::read_dir("/sys/class/drm") {
        let mut v: Vec<_> = paths.flatten().collect();
        v.sort_by_key(|e| e.file_name());
        for card in v {
            let p = card.path().join("device/power_dpm_force_performance_level");
            if let Ok(txt) = fs::read_to_string(&p) {
                let t = txt.trim().to_string();
                if !t.is_empty() {
                    return t;
                }
            }
        }
    }
    String::new()
}

fn detect_amd_x3d() -> (String, String) {
    for base in [
        "/sys/bus/platform/drivers/amd_x3d_vcache",
        "/sys/bus/wmi/drivers/amd_x3d_vcache",
    ] {
        let basep = Path::new(base);
        if !basep.exists() {
            continue;
        }
        if let Ok(entries) = fs::read_dir(basep) {
            let mut entries: Vec<_> = entries.flatten().collect();
            entries.sort_by_key(|e| e.file_name());
            for ent in entries {
                let p = ent.path().join("amd_x3d_mode");
                if let Ok(txt) = fs::read_to_string(&p) {
                    let txt = txt.trim().to_string();
                    let re = regex::Regex::new(r"\[(\w+)\]").unwrap();
                    let mode = re
                        .captures(&txt)
                        .and_then(|c| c.get(1))
                        .map(|m| m.as_str().to_string())
                        .unwrap_or(txt);
                    return (mode, p.to_string_lossy().to_string());
                }
            }
        }
    }
    (String::new(), String::new())
}

fn zram_size() -> u64 {
    let mut total = 0u64;
    if let Ok(entries) = fs::read_dir("/sys/block") {
        for ent in entries.flatten() {
            let name = ent.file_name().to_string_lossy().to_string();
            if name.starts_with("zram") {
                if let Ok(v) = fs::read_to_string(ent.path().join("disksize")) {
                    total += v.trim().parse::<u64>().unwrap_or(0);
                }
            }
        }
    }
    total
}

fn kwin_config_uncached(key: &str) -> String {
    let tool = if has("kreadconfig6") {
        "kreadconfig6"
    } else if has("kreadconfig5") {
        "kreadconfig5"
    } else {
        return String::new();
    };
    std::process::Command::new(tool)
        .args(["--file", "kwinrc", "--group", "Compositing", "--key", key])
        .env("LC_ALL", "C")
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}

fn kwin_config(key: &str) -> String {
    cached_str(format!("kwin:{}", key), CACHE_TTL_SERVICE, || {
        kwin_config_uncached(key)
    })
}

fn pipewire_rt_active_uncached() -> bool {
    let out = std::process::Command::new("pgrep")
        .args(["-x", "pipewire"])
        .env("LC_ALL", "C")
        .output();
    let pid = match out {
        Ok(o) => String::from_utf8_lossy(&o.stdout)
            .lines()
            .next()
            .unwrap_or("")
            .trim()
            .to_string(),
        Err(_) => return false,
    };
    if pid.is_empty() {
        return false;
    }
    let sched = fs::read_to_string(format!("/proc/{}/sched", pid)).unwrap_or_default();
    sched.contains("SCHED_FIFO")
        || sched.contains("SCHED_RR")
        || sched.contains("policy=1")
        || sched.contains("policy=2")
}

fn pipewire_rt_active() -> bool {
    cached_bool("pipewire_rt".to_string(), CACHE_TTL_PIPEWIRE, || {
        pipewire_rt_active_uncached()
    })
}

fn cachyos_kernel_pkg_cached() -> String {
    cached_str("cachyos_kernel_pkg".to_string(), CACHE_TTL_STATIC, || {
        let out = run(&["pacman", "-Qq"]);
        out.lines()
            .find(|line| line.starts_with("linux-cachyos"))
            .unwrap_or("")
            .to_string()
    })
}

pub fn read_status() -> Status {
    let mut st = Status {
        kernel: fs::read_to_string("/proc/sys/kernel/osrelease")
            .unwrap_or_default()
            .trim()
            .to_string(),
        ..Default::default()
    };
    if st.kernel.is_empty() {
        st.kernel = nix_uname_release();
    }
    st.is_cachyos_kernel = st.kernel.contains("cachyos");
    if st.is_cachyos_kernel && has_cached("pacman") {
        st.cachyos_kernel_pkg = cachyos_kernel_pkg_cached();
    }
    let (v, m, d) = detect_cpu();
    st.cpu_vendor = v;
    st.cpu_model = m;
    st.cpu_driver = d;
    st.cpu_governor = read("/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor");
    st.epp = read("/sys/devices/system/cpu/cpu0/cpufreq/energy_performance_preference");

    if has_cached("powerprofilesctl") {
        st.power_profile = cached_str("ppd_current".to_string(), CACHE_TTL_SERVICE, || {
            run(&["powerprofilesctl", "get"]).trim().to_string()
        });
        st.ppd_profiles = ppd_profiles_cached();
    }
    st.scx_running = scx_running();
    if has_cached("systemctl") {
        st.scx_loader_service = systemctl_state("scx_loader.service");
        st.scx_loader_active = st.scx_loader_service == "active";
        st.ananicy_service = systemctl_state("ananicy-cpp.service");
        if st.ananicy_service == "missing" {
            st.ananicy_service = systemctl_state("ananicy.service");
        }
        st.irqbalance_service = systemctl_state("irqbalance.service");
        st.ppd_service = systemctl_state("power-profiles-daemon.service");
    }
    st.tcp_cc = read("/proc/sys/net/ipv4/tcp_congestion_control");
    st.tcp_qdisc = {
        let v = read("/proc/sys/net/core/default_qdisc");
        if v.is_empty() {
            run(&["sysctl", "-n", "net.core.default_qdisc"])
                .trim()
                .to_string()
        } else {
            v
        }
    };
    st.swappiness = read("/proc/sys/vm/swappiness").parse().unwrap_or(60);
    st.vm_max_map_count = read("/proc/sys/vm/max_map_count").parse().unwrap_or(0);
    let thp = read("/sys/kernel/mm/transparent_hugepage/enabled");
    let re = regex::Regex::new(r"\[(\w+)\]").unwrap();
    st.thp = re
        .captures(&thp)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_string())
        .unwrap_or(thp);

    st.zram_size = zram_size();
    st.zram_active = st.zram_size > 0;
    st.zswap_enabled = read("/sys/module/zswap/parameters/enabled").to_uppercase() == "Y";

    st.gpus = detect_gpu_devices();
    if let Some(g) = st.gpus.first() {
        st.gpu_vendor = g.vendor.clone();
        st.gpu_name = g.model.clone();
    }
    st.amd_gpu_level = detect_amd_gpu_level();
    let (xm, xp) = detect_amd_x3d();
    st.amd_x3d_mode = xm;
    st.amd_x3d_path = xp;

    let cmdline = read("/proc/cmdline");
    st.mitigations_off = cmdline.contains("mitigations=off");
    let re2 = regex::Regex::new(r"split_lock_detect=(\w+)").unwrap();
    st.split_lock_detect = re2
        .captures(&cmdline)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_string())
        .unwrap_or_default();

    st.compositor = std::env::var("XDG_SESSION_TYPE")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "unknown".into());
    st.desktop_env = std::env::var("XDG_CURRENT_DESKTOP")
        .ok()
        .filter(|s| !s.is_empty())
        .or_else(|| std::env::var("DESKTOP_SESSION").ok())
        .unwrap_or_default();
    if st.is_kde() {
        st.kwin_allow_tearing = kwin_config("AllowTearing").to_lowercase() == "true";
        st.kwin_latency_policy = kwin_config("LatencyPolicy");
    }
    st.pipewire_rt = pipewire_rt_active();

    st.has_gamemode = has_cached("gamemoded") || pkg_cached("gamemode");
    st.has_gamescope = has_cached("gamescope") || pkg_cached("gamescope");
    st.has_mangohud = has_cached("mangohud") || pkg_cached("mangohud");
    st.has_game_performance = has_cached("game-performance");
    st.has_scx_loader = has_cached("scx_loader") || pkg_cached("scx-scheds");
    st.has_cachyos_gaming_meta = pkg_cached("cachyos-gaming-meta");
    st.has_cachyos_gaming_apps = pkg_cached("cachyos-gaming-applications");
    st.has_proton_cachyos = pkg_cached("proton-cachyos") || pkg_cached("proton-cachyos-slr");
    st.has_ananicy_cpp = pkg_cached("ananicy-cpp") || has_cached("ananicy-cpp");
    st.has_irqbalance = pkg_cached("irqbalance") || has_cached("irqbalance");
    st.has_cpupower = has_cached("cpupower");
    st.has_qdbus = has_cached("qdbus6") || has_cached("qdbus");
    st
}

fn nix_uname_release() -> String {
    std::process::Command::new("uname")
        .arg("-r")
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_stores_and_clears_values() {
        clear_status_cache(true);
        let mut calls = 0;
        let v1 = cached_str("test:key".to_string(), Duration::from_secs(60), || {
            calls += 1;
            "bir".to_string()
        });
        let v2 = cached_str("test:key".to_string(), Duration::from_secs(60), || {
            calls += 1;
            "iki".to_string()
        });
        assert_eq!(v1, "bir");
        assert_eq!(v2, "bir");
        clear_status_cache(false);
        let v3 = cached_str("test:key".to_string(), Duration::from_secs(60), || {
            calls += 1;
            "iki".to_string()
        });
        assert_eq!(v3, "iki");
        assert_eq!(calls, 2);
    }

    #[test]
    fn cache_honors_expiry() {
        clear_status_cache(true);
        let v1 = cached_bool("test:expire".to_string(), Duration::from_millis(10), || {
            true
        });
        assert!(v1);
        std::thread::sleep(Duration::from_millis(20));
        let v2 = cached_bool("test:expire".to_string(), Duration::from_millis(10), || {
            false
        });
        assert!(!v2);
    }
}
