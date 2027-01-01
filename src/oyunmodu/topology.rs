//! CPU topolojisi: `/sys/devices/system/cpu` üzerinden salt okunur tespit.
//!
//! Çekirdek numaraları koda gömülmez; SMT kardeşleri, paketler, hibrit
//! P/E çekirdekler, L3 önbellek alanları ve AMD X3D modu sysfs'ten okunur.

use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CpuInfo {
    pub cpu: u32,
    pub package_id: u32,
    pub core_id: u32,
    pub online: bool,
    /// Aynı fiziksel çekirdeği paylaşan mantıksal CPU'lar (SMT kardeşleri).
    pub threads: Vec<u32>,
    pub capacity: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CacheInfo {
    pub level: u32,
    pub kind: String,
    pub size: String,
    pub shared_cpus: Vec<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct X3dStatus {
    pub supported: bool,
    pub mode: Option<String>,
    pub device: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct CpuTopology {
    pub cpus: Vec<CpuInfo>,
    pub online_cpus: Vec<u32>,
    pub packages: usize,
    pub physical_cores: usize,
    pub logical_cpus: usize,
    pub smt_enabled: bool,
    pub hybrid: bool,
    pub performance_cpus: Vec<u32>,
    pub efficiency_cpus: Vec<u32>,
    pub l3_caches: Vec<CacheInfo>,
    pub x3d: X3dStatus,
}

/// "0-3,8-11" biçimindeki CPU listesini sıralı ve tekrarsız kimliklere çevirir.
pub fn parse_cpu_list(text: &str) -> Vec<u32> {
    let mut out = Vec::new();
    for part in text.trim().split(',') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        if let Some((a, b)) = part.split_once('-') {
            let (Ok(a), Ok(b)) = (a.trim().parse::<u32>(), b.trim().parse::<u32>()) else {
                continue;
            };
            if a <= b && b - a <= 4096 {
                out.extend(a..=b);
            }
        } else if let Ok(v) = part.parse::<u32>() {
            out.push(v);
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

/// Katı CPU listesi ayrıştırma: `0-3,8` biçimini doğrular, bozuk/boş parçada hata verir.
///
/// Kullanıcı girdisi ve privhelper doğrulaması için [`parse_cpu_list`]'tan farklı olarak
/// sessizce atlamaz. Aralıklar en fazla 4096 CPU, toplam liste en fazla 8192 CPU olabilir.
pub fn parse_cpu_list_strict(text: &str) -> Result<Vec<u32>, String> {
    const MAX_LEN: usize = 128;
    const MAX_CPU_ID: u32 = 65_535;
    const MAX_RANGE: u32 = 4096;
    const MAX_TOTAL: usize = 8192;

    // `assets/privhelper.py` içindeki `_parse_cpu_list` ile aynı kurallar:
    // boşluk kabul edilmez, aralıklar artan olmalı, değerler sınırlıdır.
    if text.is_empty() {
        return Err("CPU listesi boş.".into());
    }
    if text.len() > MAX_LEN {
        return Err("CPU listesi çok uzun (en fazla 128 karakter).".into());
    }
    if text
        .chars()
        .any(|c| c.is_ascii_whitespace() || c.is_control())
    {
        return Err("CPU listesi boşluk veya kontrol karakteri içeremez.".into());
    }
    fn num(raw: &str) -> Result<u32, String> {
        if raw.is_empty() || !raw.chars().all(|c| c.is_ascii_digit()) {
            return Err(format!("Geçersiz CPU numarası: '{raw}'."));
        }
        let n = raw
            .parse::<u32>()
            .map_err(|_| format!("Geçersiz CPU numarası: '{raw}'."))?;
        if n > MAX_CPU_ID {
            return Err(format!("CPU numarası çok büyük: {n}"));
        }
        Ok(n)
    }
    let mut out: BTreeSet<u32> = BTreeSet::new();
    for part in text.split(',') {
        if part.is_empty() {
            return Err(format!("CPU listesinde boş parça: '{text}'."));
        }
        if let Some((a, b)) = part.split_once('-') {
            let start = num(a)?;
            let end = num(b)?;
            if start > end {
                return Err(format!("CPU aralığı ters: '{part}'."));
            }
            if end - start > MAX_RANGE {
                return Err(format!("CPU aralığı çok geniş: '{part}'."));
            }
            out.extend(start..=end);
        } else {
            out.insert(num(part)?);
        }
        if out.len() > MAX_TOTAL {
            return Err("CPU listesi çok fazla CPU içeriyor.".into());
        }
    }
    if out.is_empty() {
        return Err("CPU listesi boş.".into());
    }
    Ok(out.into_iter().collect())
}

/// Verilen CPU kümesini sıralar/tekilleştirir ve tümünün çevrimiçi olduğunu doğrular.
pub fn normalize_online_cpus(cpus: &[u32], online: &[u32]) -> Result<Vec<u32>, String> {
    if cpus.is_empty() {
        return Err("CPU listesi boş.".into());
    }
    if online.is_empty() {
        return Err("Çevrimiçi CPU bilgisi okunamadı (/sys).".into());
    }
    let mut sorted = cpus.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    let missing: Vec<u32> = sorted
        .iter()
        .copied()
        .filter(|c| !online.contains(c))
        .collect();
    if !missing.is_empty() {
        return Err(format!(
            "Çevrimdışı veya bilinmeyen CPU(lar): {} (çevrimiçi: {})",
            format_cpu_list(&missing),
            format_cpu_list(online)
        ));
    }
    Ok(sorted)
}

/// CPU kimliklerini "0-1,4-5" gibi aralıklı metne çevirir.
pub fn format_cpu_list(cpus: &[u32]) -> String {
    if cpus.is_empty() {
        return "-".to_string();
    }
    let mut sorted = cpus.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    let mut parts = Vec::new();
    let mut start = sorted[0];
    let mut prev = sorted[0];
    for &cpu in sorted.iter().skip(1) {
        if cpu == prev + 1 {
            prev = cpu;
            continue;
        }
        parts.push(range_text(start, prev));
        start = cpu;
        prev = cpu;
    }
    parts.push(range_text(start, prev));
    parts.join(",")
}

fn range_text(start: u32, end: u32) -> String {
    if start == end {
        start.to_string()
    } else {
        format!("{}-{}", start, end)
    }
}

fn read_trim(path: &Path) -> Option<String> {
    fs::read_to_string(path).ok().map(|s| s.trim().to_string())
}

fn read_u32(path: &Path) -> Option<u32> {
    read_trim(path)?.parse::<u32>().ok()
}

fn read_bool(path: &Path, default: bool) -> bool {
    match read_trim(path) {
        Some(v) => v != "0" && !v.eq_ignore_ascii_case("false"),
        None => default,
    }
}

fn cpu_dirs(cpu_root: &Path) -> Vec<(u32, PathBuf)> {
    let mut dirs = Vec::new();
    let Ok(rd) = fs::read_dir(cpu_root) else {
        return dirs;
    };
    for entry in rd.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let Some(num) = name.strip_prefix("cpu") else {
            continue;
        };
        if num.is_empty() || !num.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        if let Ok(id) = num.parse::<u32>() {
            dirs.push((id, entry.path()));
        }
    }
    dirs.sort_by_key(|(id, _)| *id);
    dirs
}

fn read_threads(cpu_dir: &Path, cpu: u32) -> Vec<u32> {
    let raw = read_trim(&cpu_dir.join("topology/thread_siblings_list")).unwrap_or_default();
    let mut threads = parse_cpu_list(&raw);
    if !threads.contains(&cpu) {
        threads.push(cpu);
        threads.sort_unstable();
    }
    threads
}

fn parse_x3d_mode(raw: &str) -> String {
    let t = raw.trim();
    if let Some(start) = t.find('[') {
        if let Some(end) = t[start + 1..].find(']') {
            return t[start + 1..start + 1 + end].to_string();
        }
    }
    t.to_string()
}

fn read_x3d(sys_root: &Path) -> X3dStatus {
    for rel in [
        "bus/platform/drivers/amd_x3d_vcache",
        "bus/wmi/drivers/amd_x3d_vcache",
    ] {
        let driver = sys_root.join(rel);
        let Ok(rd) = fs::read_dir(&driver) else {
            continue;
        };
        let mut entries: Vec<_> = rd.flatten().collect();
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            let mode_path = entry.path().join("amd_x3d_mode");
            if !mode_path.exists() {
                continue;
            }
            let mode = read_trim(&mode_path).map(|m| parse_x3d_mode(&m));
            return X3dStatus {
                supported: true,
                mode,
                device: Some(entry.file_name().to_string_lossy().to_string()),
            };
        }
    }
    X3dStatus::default()
}

fn read_l3_caches(dirs: &[(u32, PathBuf)]) -> Vec<CacheInfo> {
    let mut caches: Vec<CacheInfo> = Vec::new();
    let mut seen: BTreeSet<(u32, String, String)> = BTreeSet::new();
    for (_, cpu_dir) in dirs {
        let cache_root = cpu_dir.join("cache");
        let Ok(rd) = fs::read_dir(&cache_root) else {
            continue;
        };
        let mut indexes: Vec<PathBuf> = rd
            .flatten()
            .filter(|e| {
                e.file_name()
                    .to_string_lossy()
                    .strip_prefix("index")
                    .map(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
                    .unwrap_or(false)
            })
            .map(|e| e.path())
            .collect();
        indexes.sort();
        for index in indexes {
            let level = read_u32(&index.join("level")).unwrap_or(0);
            if level != 3 {
                continue;
            }
            let kind = read_trim(&index.join("type")).unwrap_or_else(|| "Unified".into());
            let size = read_trim(&index.join("size")).unwrap_or_default();
            let shared_raw = read_trim(&index.join("shared_cpu_list")).unwrap_or_default();
            let shared_cpus = parse_cpu_list(&shared_raw);
            let key = (level, shared_raw, size.clone());
            if !seen.insert(key) {
                continue;
            }
            caches.push(CacheInfo {
                level,
                kind,
                size,
                shared_cpus,
            });
        }
    }
    caches.sort_by_key(|c| c.shared_cpus.first().copied().unwrap_or(u32::MAX));
    caches
}

/// Verilen sysfs kökünden (`/sys` veya test fikstürü) CPU topolojisini okur.
pub fn from_sysfs(sys_root: &Path) -> CpuTopology {
    let dirs = cpu_dirs(&sys_root.join("devices/system/cpu"));
    let mut cpus = Vec::with_capacity(dirs.len());
    for (cpu, dir) in &dirs {
        let package_id = read_u32(&dir.join("topology/physical_package_id")).unwrap_or(0);
        let core_id = read_u32(&dir.join("topology/core_id")).unwrap_or(*cpu);
        let online = read_bool(&dir.join("online"), true);
        let threads = read_threads(dir, *cpu);
        let capacity = read_u32(&dir.join("cpu_capacity"));
        cpus.push(CpuInfo {
            cpu: *cpu,
            package_id,
            core_id,
            online,
            threads,
            capacity,
        });
    }

    let online: Vec<&CpuInfo> = cpus.iter().filter(|c| c.online).collect();
    let online_cpus: Vec<u32> = online.iter().map(|c| c.cpu).collect();
    let physical_cores: BTreeSet<(u32, u32)> =
        online.iter().map(|c| (c.package_id, c.core_id)).collect();
    let packages: BTreeSet<u32> = online.iter().map(|c| c.package_id).collect();
    let smt_enabled = online.iter().any(|c| c.threads.len() > 1);

    let capacities: BTreeSet<u32> = online.iter().filter_map(|c| c.capacity).collect();
    let hybrid = capacities.len() > 1;
    let (performance_cpus, efficiency_cpus) = if hybrid {
        let max = *capacities.iter().max().unwrap_or(&0);
        let perf: Vec<u32> = online
            .iter()
            .filter(|c| c.capacity == Some(max))
            .map(|c| c.cpu)
            .collect();
        let eff: Vec<u32> = online
            .iter()
            .filter(|c| c.capacity.is_some_and(|cap| cap < max))
            .map(|c| c.cpu)
            .collect();
        (perf, eff)
    } else {
        (online_cpus.clone(), Vec::new())
    };

    CpuTopology {
        logical_cpus: online_cpus.len(),
        physical_cores: physical_cores.len(),
        packages: packages.len(),
        online_cpus,
        smt_enabled,
        hybrid,
        performance_cpus,
        efficiency_cpus,
        l3_caches: read_l3_caches(&dirs),
        x3d: read_x3d(sys_root),
        cpus,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    static COUNTER: AtomicU32 = AtomicU32::new(0);

    fn temp_sys(label: &str) -> PathBuf {
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "abrek-oyunmodu-topology-{}-{}-{}",
            std::process::id(),
            label,
            id
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write(path: &Path, text: &str) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, text).unwrap();
    }

    fn add_cpu(sys: &Path, cpu: u32, pkg: u32, core: u32, sib: &str, cap: Option<u32>) {
        let base = sys.join(format!("devices/system/cpu/cpu{}", cpu));
        write(&base.join("topology/physical_package_id"), &pkg.to_string());
        write(&base.join("topology/core_id"), &core.to_string());
        write(&base.join("topology/thread_siblings_list"), sib);
        if let Some(c) = cap {
            write(&base.join("cpu_capacity"), &c.to_string());
        }
    }

    #[test]
    fn parse_and_format_cpu_lists() {
        assert_eq!(parse_cpu_list("0-3,8-11"), vec![0, 1, 2, 3, 8, 9, 10, 11]);
        assert_eq!(parse_cpu_list(" 4, 2, 2 , 5-6 "), vec![2, 4, 5, 6]);
        assert_eq!(parse_cpu_list("7-3,abc,,9"), vec![9]);
        assert_eq!(parse_cpu_list("0-99999"), Vec::<u32>::new());
        assert_eq!(format_cpu_list(&[0, 1, 2, 3, 8, 9]), "0-3,8-9");
        assert_eq!(format_cpu_list(&[5]), "5");
        assert_eq!(format_cpu_list(&[]), "-");
    }

    #[test]
    fn strict_cpu_list_rejects_malformed_input() {
        assert_eq!(parse_cpu_list_strict("0-3,8").unwrap(), vec![0, 1, 2, 3, 8]);
        assert_eq!(parse_cpu_list_strict("8,8,4").unwrap(), vec![4, 8]);
        // Yinelenen aralıklar benzersiz küme olarak sayılır (privhelper ile aynı).
        assert_eq!(parse_cpu_list_strict("0-4095,0-4095").unwrap().len(), 4096);
        assert_eq!(parse_cpu_list_strict("0-4095").unwrap().len(), 4096);
        assert_eq!(parse_cpu_list_strict("65535").unwrap(), vec![65535]);
        for bad in [
            "", " ", " 8", "8 ", "0-3, 8", "0, 1", "0\t1", "0\n", "1,,2", "3-1", "a", "1-2-3",
            "1-", "-2", "+1", "1;2", "0-3,", ",0",
        ] {
            assert!(parse_cpu_list_strict(bad).is_err(), "'{bad}' kabul edildi");
        }
        // Sınırlar: aralık genişliği, toplam CPU sayısı, en büyük kimlik ve uzunluk.
        assert!(parse_cpu_list_strict("0-4097").is_err());
        assert!(parse_cpu_list_strict("0-99999").is_err());
        assert!(parse_cpu_list_strict("65536").is_err());
        assert!(parse_cpu_list_strict("0-4095,4096-8191,8192-12287").is_err());
        let too_long = format!("0,{}", "1,".repeat(70));
        assert!(too_long.len() > 128);
        assert!(parse_cpu_list_strict(&too_long).is_err());
    }

    #[test]
    fn smt_and_hybrid_detection() {
        let sys = temp_sys("hybrid");
        add_cpu(&sys, 0, 0, 0, "0-1", Some(1024));
        add_cpu(&sys, 1, 0, 0, "0-1", Some(1024));
        add_cpu(&sys, 2, 0, 1, "2-3", Some(700));
        add_cpu(&sys, 3, 0, 1, "2-3", Some(700));
        add_cpu(&sys, 4, 1, 0, "4", Some(1024));
        write(&sys.join("devices/system/cpu/cpu4/online"), "0");

        let t = from_sysfs(&sys);
        assert_eq!(t.logical_cpus, 4);
        assert_eq!(t.physical_cores, 2);
        assert_eq!(t.packages, 1);
        assert!(t.smt_enabled);
        assert!(t.hybrid);
        assert_eq!(t.performance_cpus, vec![0, 1]);
        assert_eq!(t.efficiency_cpus, vec![2, 3]);
        assert_eq!(t.online_cpus, vec![0, 1, 2, 3]);
        assert!(!t.cpus.iter().find(|c| c.cpu == 4).unwrap().online);
        let _ = fs::remove_dir_all(&sys);
    }

    #[test]
    fn homogeneous_without_smt() {
        let sys = temp_sys("homogeneous");
        for cpu in 0..4u32 {
            add_cpu(&sys, cpu, 0, cpu, &cpu.to_string(), Some(1024));
        }
        let t = from_sysfs(&sys);
        assert_eq!(t.logical_cpus, 4);
        assert_eq!(t.physical_cores, 4);
        assert!(!t.smt_enabled);
        assert!(!t.hybrid);
        assert_eq!(t.performance_cpus, vec![0, 1, 2, 3]);
        assert!(t.efficiency_cpus.is_empty());
        assert!(!t.x3d.supported);
        let _ = fs::remove_dir_all(&sys);
    }

    #[test]
    fn x3d_and_l3_caches_are_read_from_sysfs() {
        let sys = temp_sys("x3d");
        add_cpu(&sys, 0, 0, 0, "0", Some(1024));
        add_cpu(&sys, 1, 0, 1, "1", Some(1024));
        add_cpu(&sys, 2, 0, 2, "2", Some(1024));
        for cpu in 0..2u32 {
            let c = sys.join(format!("devices/system/cpu/cpu{}/cache/index3", cpu));
            write(&c.join("level"), "3");
            write(&c.join("type"), "Unified");
            write(&c.join("size"), "96M");
            write(&c.join("shared_cpu_list"), "0-1");
        }
        let c2 = sys.join("devices/system/cpu/cpu2/cache/index3");
        write(&c2.join("level"), "3");
        write(&c2.join("type"), "Unified");
        write(&c2.join("size"), "32M");
        write(&c2.join("shared_cpu_list"), "2");
        // L1/L2 gürültüsü L3 listesine girmemeli.
        let l2 = sys.join("devices/system/cpu/cpu0/cache/index2");
        write(&l2.join("level"), "2");
        write(&l2.join("size"), "1M");
        write(&l2.join("shared_cpu_list"), "0");

        let x3d = sys.join("bus/platform/drivers/amd_x3d_vcache/amd_x3d_vcache.0/amd_x3d_mode");
        write(&x3d, "[on] off\n");

        let t = from_sysfs(&sys);
        assert_eq!(t.l3_caches.len(), 2);
        assert_eq!(t.l3_caches[0].shared_cpus, vec![0, 1]);
        assert_eq!(t.l3_caches[0].size, "96M");
        assert_eq!(t.l3_caches[1].shared_cpus, vec![2]);
        assert!(t.x3d.supported);
        assert_eq!(t.x3d.mode.as_deref(), Some("on"));
        assert_eq!(t.x3d.device.as_deref(), Some("amd_x3d_vcache.0"));
        let _ = fs::remove_dir_all(&sys);
    }

    #[test]
    fn empty_sysfs_is_safe() {
        let sys = temp_sys("empty");
        let t = from_sysfs(&sys);
        assert_eq!(t.logical_cpus, 0);
        assert!(t.cpus.is_empty());
        assert!(t.l3_caches.is_empty());
        assert!(!t.x3d.supported);
        let _ = fs::remove_dir_all(&sys);
    }
}
