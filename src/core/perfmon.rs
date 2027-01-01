use std::fs;
use std::os::unix::fs::MetadataExt;
use std::sync::Mutex;
use std::time::Instant;

#[derive(Debug, Clone, Default)]
pub struct Snapshot {
    pub cpu_percent: f32,
    pub cpu_per_core: Vec<f32>,
    pub cpu_freq_mhz: f32,
    pub cpu_temp_c: f32,
    pub mem_percent: f32,
    pub mem_used: u64,
    pub mem_total: u64,
    pub mem_available: u64,
    pub swap_percent: f32,
    pub swap_used: u64,
    pub swap_total: u64,
    pub disk_percent: f32,
    pub disk_used: u64,
    pub disk_total: u64,
    pub disk_read: u64,
    pub disk_write: u64,
    pub net_sent: u64,
    pub net_recv: u64,
    pub net_sent_rate: f64,
    pub net_recv_rate: f64,
    pub disk_read_rate: f64,
    pub disk_write_rate: f64,
    pub load_avg: (f64, f64, f64),
    pub boot_time: f64,
    pub process_count: usize,
    pub gpu_busy: f32,
    pub gpu_temp_c: f32,
    pub gpu_mem_used: u64,
    pub gpu_mem_total: u64,
    pub gpu_name: String,
}

#[derive(Debug, Clone, Default)]
struct Prev {
    disk_read: u64,
    disk_write: u64,
    net_sent: u64,
    net_recv: u64,
    time: Option<Instant>,
    cpu_total: u64,
    cpu_idle: u64,
    per_core: Vec<(u64, u64)>, // (total, idle)
}

static PREV: Mutex<Option<Prev>> = Mutex::new(None);

fn read_u64(path: &str) -> u64 {
    fs::read_to_string(path)
        .ok()
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(0)
}

fn read_cpu_lines() -> Vec<(String, u64, u64)> {
    // returns (name, total, idle) for cpu and cpuN
    let mut out = Vec::new();
    if let Ok(text) = fs::read_to_string("/proc/stat") {
        for line in text.lines() {
            if !line.starts_with("cpu") {
                break;
            }
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() < 5 {
                continue;
            }
            let name = parts[0].to_string();
            let vals: Vec<u64> = parts[1..].iter().filter_map(|x| x.parse().ok()).collect();
            if vals.len() < 4 {
                continue;
            }
            let total: u64 = vals.iter().sum();
            let idle = vals.get(3).copied().unwrap_or(0) + vals.get(4).copied().unwrap_or(0); // idle + iowait
            out.push((name, total, idle));
        }
    }
    out
}

fn cpu_percent(prev: &mut Prev) -> (f32, Vec<f32>) {
    let lines = read_cpu_lines();
    let mut total_pct = 0.0f32;
    let mut per_core = Vec::new();
    for (i, (name, total, idle)) in lines.iter().enumerate() {
        if name == "cpu" {
            let dt = total.saturating_sub(prev.cpu_total);
            let di = idle.saturating_sub(prev.cpu_idle);
            total_pct = if dt == 0 {
                0.0
            } else {
                ((dt - di) as f32 / dt as f32) * 100.0
            };
            prev.cpu_total = *total;
            prev.cpu_idle = *idle;
        } else {
            let idx = i - 1; // cpu0 -> 0
            let (pt, pi) = prev.per_core.get(idx).copied().unwrap_or((0, 0));
            let dt = total.saturating_sub(pt);
            let di = idle.saturating_sub(pi);
            let pct = if dt == 0 {
                0.0
            } else {
                ((dt - di) as f32 / dt as f32) * 100.0
            };
            if prev.per_core.len() <= idx {
                prev.per_core.resize(idx + 1, (0, 0));
            }
            prev.per_core[idx] = (*total, *idle);
            per_core.push(pct);
        }
    }
    (total_pct, per_core)
}

fn read_meminfo() -> (u64, u64, u64, u64, u64, u64) {
    // (mem_total, mem_available, mem_used, swap_total, swap_free, swap_used)
    let mut total = 0u64;
    let mut avail = 0u64;
    let mut swap_total = 0u64;
    let mut swap_free = 0u64;
    if let Ok(text) = fs::read_to_string("/proc/meminfo") {
        for line in text.lines() {
            let mut parts = line.split_whitespace();
            let key = parts.next().unwrap_or("");
            let val: u64 = parts.next().unwrap_or("0").parse().unwrap_or(0);
            // values are kB
            match key {
                "MemTotal:" => total = val * 1024,
                "MemAvailable:" => avail = val * 1024,
                "SwapTotal:" => swap_total = val * 1024,
                "SwapFree:" => swap_free = val * 1024,
                _ => {}
            }
        }
    }
    let used = total.saturating_sub(avail);
    let swap_used = swap_total.saturating_sub(swap_free);
    (total, avail, used, swap_total, swap_free, swap_used)
}

fn disk_usage_root() -> (u64, u64) {
    // (total, used)
    unsafe {
        let mut s: libc::statvfs = std::mem::zeroed();
        let c = std::ffi::CString::new("/").unwrap();
        if libc::statvfs(c.as_ptr(), &mut s) == 0 {
            let total = (s.f_blocks as u64) * (s.f_frsize as u64);
            let free = (s.f_bfree as u64) * (s.f_frsize as u64);
            return (total, total.saturating_sub(free));
        }
    }
    (0, 0)
}

fn read_disk_io() -> (u64, u64) {
    // read_bytes, write_bytes from /proc/diskstats (sum of sd/nvme/vd)
    let mut read_bytes = 0u64;
    let mut write_bytes = 0u64;
    if let Ok(text) = fs::read_to_string("/proc/diskstats") {
        for line in text.lines() {
            let p: Vec<&str> = line.split_whitespace().collect();
            if p.len() < 14 {
                continue;
            }
            let name = p[2];
            if name.starts_with("loop") || name.starts_with("ram") {
                continue;
            }
            // only whole disks (skip partitions like sda1, nvme0n1p1) - rough heuristic
            let is_part =
                (name.starts_with("sd") || name.starts_with("vd") || name.starts_with("hd"))
                    && name
                        .chars()
                        .last()
                        .map(|c| c.is_ascii_digit())
                        .unwrap_or(false)
                    || (name.starts_with("nvme") && name.contains('p'));
            if is_part {
                continue;
            }
            let sectors_read: u64 = p[5].parse().unwrap_or(0);
            let sectors_written: u64 = p[9].parse().unwrap_or(0);
            read_bytes += sectors_read * 512;
            write_bytes += sectors_written * 512;
        }
    }
    (read_bytes, write_bytes)
}

fn read_net() -> (u64, u64) {
    let mut sent = 0u64;
    let mut recv = 0u64;
    if let Ok(text) = fs::read_to_string("/proc/net/dev") {
        for line in text.lines().skip(2) {
            let parts: Vec<&str> = line.split(':').collect();
            if parts.len() != 2 {
                continue;
            }
            let iface = parts[0].trim();
            if iface == "lo" {
                continue;
            }
            let cols: Vec<&str> = parts[1].split_whitespace().collect();
            if cols.len() < 16 {
                continue;
            }
            recv += cols[0].parse::<u64>().unwrap_or(0);
            sent += cols[8].parse::<u64>().unwrap_or(0);
        }
    }
    (sent, recv)
}

fn load_avg() -> (f64, f64, f64) {
    if let Ok(text) = fs::read_to_string("/proc/loadavg") {
        let p: Vec<f64> = text
            .split_whitespace()
            .filter_map(|x| x.parse().ok())
            .collect();
        if p.len() >= 3 {
            return (p[0], p[1], p[2]);
        }
    }
    (0.0, 0.0, 0.0)
}

fn boot_time() -> f64 {
    if let Ok(text) = fs::read_to_string("/proc/stat") {
        for line in text.lines() {
            if line.starts_with("btime ") {
                return line
                    .split_whitespace()
                    .nth(1)
                    .and_then(|x| x.parse().ok())
                    .unwrap_or(0.0);
            }
        }
    }
    0.0
}

fn process_count() -> usize {
    fs::read_dir("/proc")
        .map(|rd| {
            rd.flatten()
                .filter(|e| {
                    e.file_name()
                        .to_string_lossy()
                        .chars()
                        .all(|c| c.is_ascii_digit())
                })
                .count()
        })
        .unwrap_or(0)
}

fn cpu_temp() -> f32 {
    // Try hwmon temps with common labels
    if let Ok(entries) = fs::read_dir("/sys/class/hwmon") {
        let mut best: f32 = 0.0;
        for ent in entries.flatten() {
            let dir = ent.path();
            let name = fs::read_to_string(dir.join("name"))
                .unwrap_or_default()
                .trim()
                .to_string();
            if !["coretemp", "k10temp", "zenpower", "cpu_thermal", "acpitz"]
                .iter()
                .any(|k| name == *k)
            {
                continue;
            }
            // look for temp*_input
            if let Ok(files) = fs::read_dir(&dir) {
                for f in files.flatten() {
                    let fname = f.file_name().to_string_lossy().to_string();
                    if fname.starts_with("temp") && fname.ends_with("_input") {
                        let val: f32 = fs::read_to_string(f.path())
                            .ok()
                            .and_then(|s| s.trim().parse::<f32>().ok())
                            .unwrap_or(0.0)
                            / 1000.0;
                        let label_path = dir.join(fname.replace("_input", "_label"));
                        let label = fs::read_to_string(label_path).unwrap_or_default();
                        let label = label.trim();
                        if (label == "Package id 0"
                            || label == "Tctl"
                            || label == "Tdie"
                            || label.is_empty()
                            || label.contains("Package"))
                            && val > 0.0
                        {
                            return val;
                        }
                        if val > best {
                            best = val;
                        }
                    }
                }
            }
        }
        if best > 0.0 {
            return best;
        }
    }
    0.0
}

fn gpu_info() -> (f32, f32, u64, u64, String) {
    let mut busy = 0.0f32;
    let mut temp = 0.0f32;
    let mut mem_u = 0u64;
    let mut mem_t = 0u64;
    let mut name = String::new();

    // AMD / Intel sysfs
    if let Ok(cards) = fs::read_dir("/sys/class/drm") {
        let mut cards: Vec<_> = cards.flatten().collect();
        cards.sort_by_key(|e| e.file_name());
        for card in cards {
            let cname = card.file_name().to_string_lossy().to_string();
            if !cname.starts_with("card") || !cname[4..].chars().all(|c| c.is_ascii_digit()) {
                continue;
            }
            let dev = card.path().join("device");
            if !dev.exists() {
                continue;
            }
            if let Ok(v) = fs::read_to_string(dev.join("gpu_busy_percent")) {
                busy = v.trim().parse().unwrap_or(0.0);
            }
            mem_u = read_u64(&dev.join("mem_info_vram_used").to_string_lossy());
            mem_t = read_u64(&dev.join("mem_info_vram_total").to_string_lossy());
            let hwmon_dir = dev.join("hwmon");
            if let Ok(hws) = fs::read_dir(&hwmon_dir) {
                for hw in hws.flatten() {
                    if let Ok(files) = fs::read_dir(hw.path()) {
                        for f in files.flatten() {
                            let fname = f.file_name().to_string_lossy().to_string();
                            if fname.starts_with("temp") && fname.ends_with("_input") {
                                let v: f32 = fs::read_to_string(f.path())
                                    .ok()
                                    .and_then(|s| s.trim().parse::<f32>().ok())
                                    .unwrap_or(0.0)
                                    / 1000.0;
                                if v > temp {
                                    temp = v;
                                }
                            }
                        }
                    }
                }
            }
            if busy > 0.0 || mem_t > 0 {
                break;
            }
        }
    }

    // NVIDIA fallback
    if busy == 0.0 && which::which("nvidia-smi").is_ok() {
        if let Ok(out) = std::process::Command::new("nvidia-smi")
            .args([
                "--query-gpu=utilization.gpu,temperature.gpu,memory.used,memory.total,name",
                "--format=csv,noheader,nounits",
            ])
            .output()
        {
            let line = String::from_utf8_lossy(&out.stdout)
                .lines()
                .next()
                .unwrap_or("")
                .to_string();
            let parts: Vec<String> = line.split(',').map(|x| x.trim().to_string()).collect();
            if parts.len() >= 5 {
                busy = parts[0].parse().unwrap_or(0.0);
                temp = parts[1].parse().unwrap_or(0.0);
                let mu_mib: f64 = parts[2].parse().unwrap_or(0.0);
                let mt_mib: f64 = parts[3].parse().unwrap_or(0.0);
                mem_u = (mu_mib * 1024.0 * 1024.0) as u64;
                mem_t = (mt_mib * 1024.0 * 1024.0) as u64;
                name = parts[4].clone();
            }
        }
    }

    (busy, temp, mem_u, mem_t, name)
}

pub fn snapshot() -> Snapshot {
    let mut s = Snapshot::default();
    let mut prev = PREV.lock().unwrap();
    if prev.is_none() {
        *prev = Some(Prev::default());
        // prime cpu
        let _ = read_cpu_lines();
    }
    let p = prev.as_mut().unwrap();

    let (cpu_pct, per_core) = cpu_percent(p);
    s.cpu_percent = cpu_pct;
    s.cpu_per_core = per_core;

    // freq
    if let Ok(text) = fs::read_to_string("/sys/devices/system/cpu/cpu0/cpufreq/scaling_cur_freq") {
        s.cpu_freq_mhz = text.trim().parse::<f32>().unwrap_or(0.0) / 1000.0;
    }
    s.cpu_temp_c = cpu_temp();

    let (mt, ma, mu, st, _sf, su) = read_meminfo();
    s.mem_total = mt;
    s.mem_available = ma;
    s.mem_used = mu;
    s.mem_percent = if mt == 0 {
        0.0
    } else {
        (mu as f32 / mt as f32) * 100.0
    };
    s.swap_total = st;
    s.swap_used = su;
    s.swap_percent = if st == 0 {
        0.0
    } else {
        (su as f32 / st as f32) * 100.0
    };

    let (dt, du) = disk_usage_root();
    s.disk_total = dt;
    s.disk_used = du;
    s.disk_percent = if dt == 0 {
        0.0
    } else {
        (du as f32 / dt as f32) * 100.0
    };

    let (dr, dw) = read_disk_io();
    let (ns, nr) = read_net();
    let now = Instant::now();
    if let Some(t0) = p.time {
        let elapsed = t0.elapsed().as_secs_f64().max(1e-6);
        let drd = dr.saturating_sub(p.disk_read);
        let dwd = dw.saturating_sub(p.disk_write);
        let dns = ns.saturating_sub(p.net_sent);
        let dnr = nr.saturating_sub(p.net_recv);
        s.disk_read = drd;
        s.disk_write = dwd;
        s.disk_read_rate = drd as f64 / elapsed;
        s.disk_write_rate = dwd as f64 / elapsed;
        s.net_sent_rate = dns as f64 / elapsed;
        s.net_recv_rate = dnr as f64 / elapsed;
    } else {
        s.disk_read = 0;
        s.disk_write = 0;
        s.disk_read_rate = 0.0;
        s.disk_write_rate = 0.0;
        s.net_sent_rate = 0.0;
        s.net_recv_rate = 0.0;
    }
    s.net_sent = ns;
    s.net_recv = nr;
    p.disk_read = dr;
    p.disk_write = dw;
    p.net_sent = ns;
    p.net_recv = nr;
    p.time = Some(now);

    s.load_avg = load_avg();
    s.boot_time = boot_time();
    s.process_count = process_count();

    let (gb, gt, gmu, gmt, gname) = gpu_info();
    s.gpu_busy = gb;
    s.gpu_temp_c = gt;
    s.gpu_mem_used = gmu;
    s.gpu_mem_total = gmt;
    s.gpu_name = gname;
    s
}

#[derive(Debug, Clone)]
pub struct ProcInfo {
    pub pid: i32,
    pub name: String,
    pub username: String,
    pub memory_percent: f32,
    pub cpu_percent: f32,
    pub rss: u64,
}

pub fn top_processes(by: &str, n: usize) -> Vec<ProcInfo> {
    let mut procs = Vec::new();
    let (mt, _, _, _, _, _) = read_meminfo();
    let rd = match fs::read_dir("/proc") {
        Ok(r) => r,
        Err(_) => return procs,
    };
    for ent in rd.flatten() {
        let fname = ent.file_name().to_string_lossy().to_string();
        if !fname.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let pid: i32 = fname.parse().unwrap_or(0);
        let comm = fs::read_to_string(ent.path().join("comm"))
            .unwrap_or_default()
            .trim()
            .to_string();
        if comm.is_empty() {
            continue;
        }
        // rss from statm
        let statm = fs::read_to_string(ent.path().join("statm")).unwrap_or_default();
        let rss_pages: u64 = statm
            .split_whitespace()
            .nth(1)
            .and_then(|x| x.parse().ok())
            .unwrap_or(0);
        let rss = rss_pages * 4096;
        let mem_pct = if mt == 0 {
            0.0
        } else {
            (rss as f32 / mt as f32) * 100.0
        };
        // cpu% rough: not tracking per-process delta here; keep 0 for simplicity (UI still sorts by mem)
        let username = fs::metadata(ent.path())
            .ok()
            .map(|m| {
                let uid = m.uid();
                // resolve uid -> name best-effort
                if let Ok(passwd) = fs::read_to_string("/etc/passwd") {
                    for line in passwd.lines() {
                        let parts: Vec<&str> = line.split(':').collect();
                        if parts.len() >= 3 && parts[2].parse::<u32>().ok() == Some(uid) {
                            return parts[0].to_string();
                        }
                    }
                }
                uid.to_string()
            })
            .unwrap_or_default();
        procs.push(ProcInfo {
            pid,
            name: comm,
            username,
            memory_percent: mem_pct,
            cpu_percent: 0.0,
            rss,
        });
    }
    if by == "cpu" {
        procs.sort_by(|a, b| {
            b.cpu_percent
                .partial_cmp(&a.cpu_percent)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
    } else {
        procs.sort_by(|a, b| {
            b.memory_percent
                .partial_cmp(&a.memory_percent)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
    }
    procs.truncate(n);
    procs
}

pub fn uptime_seconds() -> u64 {
    let bt = boot_time() as u64;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    now.saturating_sub(bt)
}

pub fn format_uptime(seconds: u64) -> String {
    let d = seconds / 86400;
    let h = (seconds % 86400) / 3600;
    let m = (seconds % 3600) / 60;
    if d > 0 {
        format!("{}g {}s {}d", d, h, m)
    } else if h > 0 {
        format!("{}s {}d", h, m)
    } else {
        format!("{}d", m)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_uptime_units() {
        assert_eq!(format_uptime(0), "0d");
        assert_eq!(format_uptime(59), "0d");
        assert_eq!(format_uptime(60), "1d");
        assert_eq!(format_uptime(3600), "1s 0d");
        assert_eq!(format_uptime(3660), "1s 1d");
        assert_eq!(format_uptime(86400 + 3 * 3600 + 5 * 60), "1g 3s 5d");
    }

    #[test]
    fn snapshot_reads_linux_system_metrics() {
        let s = snapshot();
        assert!(s.mem_total > 0, "MemTotal okunmalı");
        assert!(s.mem_used <= s.mem_total);
        assert!((0.0..=100.0).contains(&s.mem_percent));
        assert!((0.0..=100.0).contains(&s.swap_percent));
        assert!(s.disk_total > 0, "statvfs okunmalı");
        assert!((0.0..=100.0).contains(&s.disk_percent));
        assert!(s.process_count > 0, "/proc taranmalı");
        assert!(s.cpu_percent.is_finite() && s.cpu_percent >= 0.0);
        assert!(s.load_avg.0 >= 0.0);
        assert!(s.boot_time > 0.0);
        // İkinci örnekte oranlar hesaplanabilir olmalı.
        let s2 = snapshot();
        assert!(s2.net_recv_rate >= 0.0 && s2.disk_write_rate >= 0.0);
    }

    #[test]
    fn top_processes_returns_sorted_limited_list() {
        let procs = top_processes("memory", 5);
        assert!(procs.len() <= 5);
        assert!(!procs.is_empty(), "en az bir süreç beklenir");
        for p in &procs {
            assert!(p.pid > 0);
            assert!(!p.name.is_empty());
            assert!(p.memory_percent >= 0.0);
        }
        for w in procs.windows(2) {
            assert!(w[0].memory_percent >= w[1].memory_percent);
        }
    }
}
