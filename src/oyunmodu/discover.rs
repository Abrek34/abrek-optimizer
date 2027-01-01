//! 0. aşama — Keşif: sistemi değiştirmeden kısa sistem raporu üretir.
//!
//! Bu modül yalnızca `/sys`, `/proc`, `/etc` ve salt okunur `systemctl show`
//! sorguları kullanır. Hiçbir ayarı değiştirmez, dosya yazmaz.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::irq::{self, IrqSnapshot, PciDevice};
use super::topology::{self, format_cpu_list, CpuTopology};

#[derive(Debug, Clone)]
pub struct SystemRoots {
    pub sys: PathBuf,
    pub proc_root: PathBuf,
    pub etc: PathBuf,
    /// Canlı sistem sorguları (PATH, systemctl, /proc süreçleri, ortam) yapılsın mı?
    /// Birim testleri fikstür kökleriyle `false` kullanır.
    pub host_probes: bool,
}

impl Default for SystemRoots {
    fn default() -> Self {
        Self {
            sys: PathBuf::from("/sys"),
            proc_root: PathBuf::from("/proc"),
            etc: PathBuf::from("/etc"),
            host_probes: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct SystemInfo {
    pub hostname: String,
    pub distro: String,
    pub kernel: String,
    pub cpu_model: String,
    pub memory_total_kb: Option<u64>,
    pub session_type: String,
    pub desktop: String,
    pub steam_dirs: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct CgroupStatus {
    pub v2: bool,
    pub controllers: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct SchedExtStatus {
    pub supported: bool,
    pub state: Option<String>,
    pub running_ops: Option<String>,
    pub loader_service: Option<String>,
    pub tools: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct IrqbalanceStatus {
    pub installed: bool,
    pub path: Option<String>,
    pub service: Option<String>,
    pub running: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct GameModeStatus {
    pub installed: bool,
    pub path: Option<String>,
    pub service: Option<String>,
    pub running: bool,
    pub mangohud: bool,
    pub gamescope: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiscoveryReport {
    pub stage: u8,
    pub version: String,
    pub readonly: bool,
    pub system: SystemInfo,
    pub topology: CpuTopology,
    pub gpus: Vec<PciDevice>,
    pub cgroup: CgroupStatus,
    pub sched_ext: SchedExtStatus,
    pub irqbalance: IrqbalanceStatus,
    pub gamemode: GameModeStatus,
    pub tools: BTreeMap<String, Option<String>>,
    pub irqs: IrqSnapshot,
    pub notes: Vec<String>,
    pub bottleneck_guide: Vec<String>,
}

fn read_trim(path: &Path) -> Option<String> {
    fs::read_to_string(path)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn read_os_release(etc: &Path) -> String {
    let text = fs::read_to_string(etc.join("os-release")).unwrap_or_default();
    let mut pretty = None;
    let mut name = None;
    for line in text.lines() {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = value
            .trim()
            .trim_matches('"')
            .trim_matches('\'')
            .to_string();
        if value.is_empty() {
            continue;
        }
        match key.trim() {
            "PRETTY_NAME" => pretty = Some(value),
            "NAME" => name = Some(value),
            _ => {}
        }
    }
    pretty.or(name).unwrap_or_else(|| "Bilinmiyor".to_string())
}

fn read_cpu_model(proc_root: &Path) -> String {
    let text = fs::read_to_string(proc_root.join("cpuinfo")).unwrap_or_default();
    for key in ["model name", "Hardware", "Processor"] {
        for line in text.lines() {
            if let Some((k, v)) = line.split_once(':') {
                if k.trim().eq_ignore_ascii_case(key) {
                    let v = v.trim();
                    if !v.is_empty() && !v.eq_ignore_ascii_case("processor") {
                        return v.to_string();
                    }
                }
            }
        }
    }
    "Bilinmiyor".to_string()
}

fn read_mem_total(proc_root: &Path) -> Option<u64> {
    let text = fs::read_to_string(proc_root.join("meminfo")).ok()?;
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("MemTotal:") {
            return rest.split_whitespace().next()?.parse::<u64>().ok();
        }
    }
    None
}

fn read_cgroup(sys_root: &Path) -> CgroupStatus {
    let root = sys_root.join("fs/cgroup");
    let controllers_path = root.join("cgroup.controllers");
    let v2 = controllers_path.exists() || root.join("cgroup.procs").exists();
    let controllers = fs::read_to_string(&controllers_path)
        .map(|t| t.split_whitespace().map(str::to_string).collect())
        .unwrap_or_default();
    CgroupStatus { v2, controllers }
}

fn read_sched_ext(sys_root: &Path) -> SchedExtStatus {
    let base = sys_root.join("kernel/sched_ext");
    let supported = base.is_dir();
    SchedExtStatus {
        supported,
        state: read_trim(&base.join("state")),
        running_ops: read_trim(&base.join("root/ops")),
        loader_service: None,
        tools: Vec::new(),
    }
}

fn find_bin(names: &[&str]) -> Option<String> {
    for name in names {
        if let Ok(path) = which::which(name) {
            return Some(path.to_string_lossy().to_string());
        }
    }
    None
}

fn systemd_unit_state(unit: &str) -> Option<String> {
    if which::which("systemctl").is_err() {
        return None;
    }
    let out = Command::new("systemctl")
        .args(["show", unit, "-p", "LoadState", "-p", "ActiveState"])
        .env("LC_ALL", "C")
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let mut load = None;
    let mut active = None;
    for line in text.lines() {
        if let Some(v) = line.strip_prefix("LoadState=") {
            load = Some(v.trim().to_string());
        } else if let Some(v) = line.strip_prefix("ActiveState=") {
            active = Some(v.trim().to_string());
        }
    }
    if load.as_deref() == Some("loaded") {
        active
    } else {
        None
    }
}

fn running_processes() -> Vec<String> {
    let mut names = Vec::new();
    let Ok(rd) = fs::read_dir("/proc") else {
        return names;
    };
    for entry in rd.flatten() {
        let file_name = entry.file_name();
        let name = file_name.to_string_lossy();
        if name.is_empty() || !name.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        if let Ok(comm) = fs::read_to_string(entry.path().join("comm")) {
            let comm = comm.trim();
            if !comm.is_empty() {
                names.push(comm.to_string());
            }
        }
    }
    names.sort();
    names.dedup();
    names
}

fn detect_steam_dirs() -> Vec<String> {
    let Some(home) = std::env::var_os("HOME") else {
        return Vec::new();
    };
    let home = PathBuf::from(home);
    let mut found = Vec::new();
    for rel in [
        ".steam/steam",
        ".local/share/Steam",
        ".var/app/com.valvesoftware.Steam",
    ] {
        let path = home.join(rel);
        if path.is_dir() {
            found.push(path.to_string_lossy().to_string());
        }
    }
    found
}

const TOOL_SPECS: &[(&str, &[&str])] = &[
    ("mangohud", &["mangohud", "mangoHud"]),
    ("gamemoded", &["gamemoded"]),
    ("gamescope", &["gamescope"]),
    ("irqbalance", &["irqbalance"]),
    ("scx_loader", &["scx_loader"]),
    ("scx_lavd", &["scx_lavd"]),
    ("scx_bpfland", &["scx_bpfland"]),
    ("scx_rusty", &["scx_rusty"]),
    ("powerprofilesctl", &["powerprofilesctl"]),
    ("cpupower", &["cpupower"]),
    ("tuned", &["tuned"]),
    ("nvidia-smi", &["nvidia-smi"]),
    ("steam", &["steam"]),
];

/// CPU/GPU tıkanıklığını ayırt etmek için ölçüm planı (statik rehber).
pub fn bottleneck_guide() -> Vec<String> {
    vec![
        "Referans ölçüm: aynı sahneyi MangoHud CSV kaydıyla en az 7 kez, dönüşümlü/rastgele sırayla çalıştır; ortalama FPS, %1 ve %0,1 low ile kare süresi dağılımını kaydet.".to_string(),
        "GPU tıkanıklığı: GPU kullanımı oyun boyunca %95-100'e yaklaşıyorsa ve çözünürlük/grafik ayarları düşürülünce FPS artıyorsa oyun GPU'ya bağlıdır; CPU çekirdek ayırma kazancı sınırlı kalır.".to_string(),
        "CPU tıkanıklığı: GPU kullanımı %85'in altında kalırken oyunun ana/render thread'i tek çekirdekte ~%100'e yaklaşıyorsa veya grafik ayarlarını düşürmek FPS'i artırmıyorsa oyun CPU'ya bağlıdır; çekirdek/IRQ deneyleri anlamlıdır.".to_string(),
        "Ayrım testi: aynı sahnede çözünürlüğü düşür (GPU yükü azalır); FPS belirgin artıyorsa GPU, değişmiyorsa CPU sınırlıyordur. Şüphedeysen GPU ve CPU kullanımını aynı MangoHud kaydında birlikte incele.".to_string(),
        "Ek kanıt: /proc/pressure/cpu (PSI), thread başına CPU süresi, göç sayısı ve kesme dağılımı; kare süresi sıçramalarının CPU zamanlamasından mı GPU beklemesinden mi geldiğini ayırt etmek için kullanılır.".to_string(),
        "Sanal GPU (VM) varsa FPS/gecikme sonuçları fiziksel GPU davranışını temsil etmez; bu ortamda yalnızca ölçüm yöntemini ve araç zincirini doğrula.".to_string(),
    ]
}

fn tool_summary(report: &DiscoveryReport, key: &str) -> &'static str {
    if report.tools.get(key).map(|v| v.is_some()).unwrap_or(false) {
        "var"
    } else {
        "yok"
    }
}

fn build_notes(r: &DiscoveryReport) -> Vec<String> {
    let mut notes = Vec::new();
    let t = &r.topology;
    if t.logical_cpus == 0 {
        notes.push("CPU topolojisi sysfs'ten okunamadı; /sys erişimini kontrol edin.".to_string());
    } else if t.smt_enabled {
        notes.push(format!(
            "SMT açık: {} mantıksal CPU, {} fiziksel çekirdek. Kardeş thread ayırma senaryosu test edilebilir.",
            t.logical_cpus, t.physical_cores
        ));
    } else {
        notes.push(format!(
            "SMT kapalı / kardeş thread yok: {} mantıksal = {} fiziksel çekirdek. SMT'ye özel ayırma senaryosu bu makinede anlamsız.",
            t.logical_cpus, t.physical_cores
        ));
    }
    if t.hybrid {
        notes.push(format!(
            "Hibrit P/E çekirdek tespit edildi: P={} E={} (cpu_capacity farkına göre).",
            format_cpu_list(&t.performance_cpus),
            format_cpu_list(&t.efficiency_cpus)
        ));
    } else if t.logical_cpus > 0 {
        notes.push(
            "Hibrit P/E çekirdek yok (homojen çekirdekler); P/E sabitleme testi geçersiz."
                .to_string(),
        );
    }
    if t.x3d.supported {
        notes.push(format!(
            "AMD X3D arayüzü bulundu: mod={} ({}).",
            t.x3d.mode.as_deref().unwrap_or("?"),
            t.x3d.device.as_deref().unwrap_or("?")
        ));
    } else if t.logical_cpus > 0 {
        notes.push(
            "AMD X3D sysfs arayüzü yok; X3D'ye özel çekirdek seçimi bu makinede uygulanamaz."
                .to_string(),
        );
    }

    if r.gpus.is_empty() {
        notes.push("PCI GPU aygıtı bulunamadı (sanal ortam olabilir).".to_string());
    }
    for g in &r.gpus {
        if irq::is_virtual_gpu(&g.vendor_id, g.driver.as_deref()) {
            notes.push(format!(
                "Sanal GPU tespit edildi: {} [{}:{}] sürücü {} — FPS/gecikme ölçümleri fiziksel GPU davranışını temsil etmez.",
                g.vendor_label(),
                g.vendor_id,
                g.device_id,
                g.driver.as_deref().unwrap_or("?")
            ));
        }
    }
    for line in r.irqs.gpu_lines() {
        if line.kinds.len() > 1 || line.labels.contains(',') {
            let irq_no = line
                .irq
                .map(|n| n.to_string())
                .unwrap_or_else(|| "?".to_string());
            notes.push(format!(
                "GPU IRQ {} paylaşılıyor ({}): IRQ taşıma bu hattaki diğer aygıtları da etkiler; hattı bölmek her zaman mümkün olmayabilir.",
                irq_no, line.labels
            ));
        }
    }

    if r.cgroup.v2 {
        if r.cgroup.controllers.iter().any(|c| c == "cpuset") {
            notes.push("cgroup v2 + cpuset denetleyicisi mevcut; systemd --runtime cpuset ayırma (5. aşama) için uygun.".to_string());
        } else {
            notes.push("cgroup v2 var ama cpuset denetleyicisi etkin değil; cpuset ayırma (5. aşama) şu an uygun değil.".to_string());
        }
    } else {
        notes.push(
            "cgroup v2 bulunamadı; systemd --runtime cpuset ayırma (5. aşama) desteklenmiyor."
                .to_string(),
        );
    }

    if r.sched_ext.supported {
        let state = r.sched_ext.state.as_deref().unwrap_or("bilinmiyor");
        if r.sched_ext.tools.is_empty() {
            notes.push(format!(
                "sched_ext arayüzü var (durum: {}); kurulu scx zamanlayıcısı yok, scx testi için paket gerekli.",
                state
            ));
        } else {
            notes.push(format!(
                "sched_ext arayüzü var (durum: {}); kurulu scx araçları: {}. Elle testten önce zamanlayıcının nasıl etkinleştirileceği doğrulanmalı.",
                state,
                r.sched_ext.tools.join(", ")
            ));
        }
    } else {
        notes.push("Çekirdekte sched_ext arayüzü yok; scx_lavd testi atlanmalı.".to_string());
    }

    if r.irqbalance.installed {
        let state = r.irqbalance.service.as_deref().unwrap_or("servis yok");
        if r.irqbalance.running {
            notes.push(format!(
                "irqbalance çalışıyor (servis: {}); IRQ sabitleme deneyinden önce çakışma yönetilmeli (kalıcı ayar yapılmadan).",
                state
            ));
        } else {
            notes.push(format!(
                "irqbalance kurulu (servis: {}), çalışmıyor; IRQ deneyleri çakışmasız yapılabilir.",
                state
            ));
        }
    } else {
        notes.push(
            "irqbalance kurulu değil; IRQ yönlendirme deneyleri çakışma olmadan yapılabilir."
                .to_string(),
        );
    }

    if r.gamemode.installed {
        notes.push(format!(
            "GameMode kurulu (gamemoded, çalışıyor={}); servis={}.",
            r.gamemode.running,
            r.gamemode.service.as_deref().unwrap_or("?")
        ));
    } else {
        notes.push(
            "GameMode (gamemoded) kurulu değil; karşılaştırma aşaması için kurulması gerekir."
                .to_string(),
        );
    }
    if !r.gamemode.mangohud {
        notes.push("MangoHud kurulu değil; kıyaslama CSV kayıtları için gerekli.".to_string());
    }
    if !r.gamemode.gamescope {
        notes.push(
            "Gamescope kurulu değil (isteğe bağlı; oyun sarmalayıcı testleri için sonra değerlendirilir)."
                .to_string(),
        );
    }
    if r.system.steam_dirs.is_empty() && tool_summary(r, "steam") == "yok" {
        notes.push(
            "Steam kütüphanesi/başlatıcı bulunamadı; test oyunu, başlatıcı ve sahne kullanıcı tarafından belirlenmeli."
                .to_string(),
        );
    }
    notes
}

impl DiscoveryReport {
    /// Canlı sistemde 0. aşama raporunu toplar.
    pub fn collect() -> Self {
        Self::collect_with(&SystemRoots::default())
    }

    /// Belirtilen köklerden rapor toplar (testler için fikstür kökleri verilebilir).
    pub fn collect_with(roots: &SystemRoots) -> Self {
        let topology = topology::from_sysfs(&roots.sys);
        let pci = irq::scan_pci(&roots.sys);
        let gpus: Vec<PciDevice> = pci.iter().filter(|d| d.is_gpu()).cloned().collect();
        let interrupts_text =
            fs::read_to_string(roots.proc_root.join("interrupts")).unwrap_or_default();
        let irq_lines = irq::parse_proc_interrupts(&interrupts_text, &pci);
        let irqs = irq::summarize(irq_lines, 32);

        let mut cgroup = read_cgroup(&roots.sys);
        cgroup.controllers.sort();

        let system = SystemInfo {
            hostname: read_trim(&roots.proc_root.join("sys/kernel/hostname")).unwrap_or_default(),
            distro: read_os_release(&roots.etc),
            kernel: read_trim(&roots.proc_root.join("sys/kernel/osrelease")).unwrap_or_default(),
            cpu_model: read_cpu_model(&roots.proc_root),
            memory_total_kb: read_mem_total(&roots.proc_root),
            session_type: String::new(),
            desktop: String::new(),
            steam_dirs: Vec::new(),
        };

        let mut sched_ext = read_sched_ext(&roots.sys);
        let mut tools: BTreeMap<String, Option<String>> = BTreeMap::new();
        let mut gamemode = GameModeStatus::default();
        let mut irqbalance = IrqbalanceStatus::default();
        let mut session_type = String::new();
        let mut desktop = String::new();
        let mut steam_dirs = Vec::new();

        if roots.host_probes {
            for (key, candidates) in TOOL_SPECS {
                tools.insert((*key).to_string(), find_bin(candidates));
            }
            sched_ext.loader_service = systemd_unit_state("scx_loader.service");
            let processes = running_processes();
            let scx_procs: Vec<String> = processes
                .iter()
                .filter(|p| p.starts_with("scx_") && p.as_str() != "scx_loader")
                .cloned()
                .collect();
            if sched_ext.running_ops.is_none() {
                sched_ext.running_ops = scx_procs.first().cloned();
            }
            sched_ext.tools = tools
                .iter()
                .filter(|(k, v)| k.starts_with("scx_") && k.as_str() != "scx_loader" && v.is_some())
                .map(|(k, _)| k.clone())
                .collect();

            gamemode = GameModeStatus {
                installed: tools.get("gamemoded").map(|v| v.is_some()).unwrap_or(false),
                path: tools.get("gamemoded").cloned().flatten(),
                service: systemd_unit_state("gamemode.service"),
                running: processes.iter().any(|p| p == "gamemoded"),
                mangohud: tools.get("mangohud").map(|v| v.is_some()).unwrap_or(false),
                gamescope: tools.get("gamescope").map(|v| v.is_some()).unwrap_or(false),
            };
            irqbalance = IrqbalanceStatus {
                installed: tools
                    .get("irqbalance")
                    .map(|v| v.is_some())
                    .unwrap_or(false),
                path: tools.get("irqbalance").cloned().flatten(),
                service: systemd_unit_state("irqbalance.service"),
                running: processes.iter().any(|p| p == "irqbalance"),
            };
            session_type = std::env::var("XDG_SESSION_TYPE").unwrap_or_default();
            desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
            steam_dirs = detect_steam_dirs();
        }

        let mut report = DiscoveryReport {
            stage: 0,
            version: env!("CARGO_PKG_VERSION").to_string(),
            readonly: true,
            system: SystemInfo {
                session_type,
                desktop,
                steam_dirs,
                ..system
            },
            topology,
            gpus,
            cgroup,
            sched_ext,
            irqbalance,
            gamemode,
            tools,
            irqs,
            notes: Vec::new(),
            bottleneck_guide: bottleneck_guide(),
        };
        report.notes = build_notes(&report);
        report
    }

    pub fn to_json_pretty(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_else(|_| "{}".to_string())
    }

    pub fn format_text(&self) -> String {
        let mut out = String::new();
        let line = "=".repeat(72);
        out.push_str(&format!(
            "Oyunmodu {}. Aşama — Keşif Raporu (salt okunur)\n{}\n",
            self.stage, line
        ));
        out.push_str(&format!(
            "Sistem    : {} | çekirdek {} | {}\n",
            if self.system.distro.is_empty() {
                "Bilinmiyor"
            } else {
                &self.system.distro
            },
            if self.system.kernel.is_empty() {
                "?"
            } else {
                &self.system.kernel
            },
            if self.system.hostname.is_empty() {
                "-"
            } else {
                &self.system.hostname
            }
        ));
        if !self.system.session_type.is_empty() || !self.system.desktop.is_empty() {
            out.push_str(&format!(
                "Oturum    : {} / {}\n",
                if self.system.session_type.is_empty() {
                    "-"
                } else {
                    &self.system.session_type
                },
                if self.system.desktop.is_empty() {
                    "-"
                } else {
                    &self.system.desktop
                }
            ));
        }
        if let Some(kb) = self.system.memory_total_kb {
            out.push_str(&format!(
                "Bellek    : {:.1} GiB\n",
                kb as f64 / 1024.0 / 1024.0
            ));
        }
        out.push_str(&format!("CPU       : {}\n", self.system.cpu_model));

        let t = &self.topology;
        out.push_str(&format!(
            "Topoloji  : {} mantıksal CPU / {} fiziksel çekirdek / {} paket\n",
            t.logical_cpus, t.physical_cores, t.packages
        ));
        out.push_str(&format!(
            "            SMT: {} | Hibrit (P/E): {} | X3D: {}\n",
            if t.smt_enabled { "açık" } else { "kapalı" },
            if t.hybrid { "evet" } else { "hayır" },
            if t.x3d.supported {
                t.x3d.mode.as_deref().unwrap_or("destekli")
            } else {
                "yok"
            }
        ));
        if t.hybrid {
            out.push_str(&format!(
                "            P çekirdekleri: {} | E çekirdekleri: {}\n",
                format_cpu_list(&t.performance_cpus),
                format_cpu_list(&t.efficiency_cpus)
            ));
        } else if !t.online_cpus.is_empty() {
            out.push_str(&format!(
                "            Çevrimiçi çekirdekler: {}\n",
                format_cpu_list(&t.online_cpus)
            ));
        }
        if !t.l3_caches.is_empty() {
            let l3: Vec<String> = t
                .l3_caches
                .iter()
                .map(|c| format!("{} (CPU {})", c.size, format_cpu_list(&c.shared_cpus)))
                .collect();
            out.push_str(&format!("            L3: {}\n", l3.join(" | ")));
        }

        if self.gpus.is_empty() {
            out.push_str("GPU       : PCI GPU bulunamadı\n");
        } else {
            out.push_str("GPU       :\n");
            for g in &self.gpus {
                out.push_str(&format!(
                    "  - {} {} [{}:{}] sürücü={} IRQ={}\n",
                    g.address,
                    g.vendor_label(),
                    g.vendor_id,
                    g.device_id,
                    g.driver.as_deref().unwrap_or("yok"),
                    g.irq
                        .map(|n| n.to_string())
                        .unwrap_or_else(|| "yok".to_string())
                ));
            }
        }

        out.push_str(&format!(
            "cgroup v2 : {}",
            if self.cgroup.v2 { "evet" } else { "hayır" }
        ));
        if !self.cgroup.controllers.is_empty() {
            out.push_str(&format!(" ({})", self.cgroup.controllers.join(" ")));
        }
        out.push('\n');

        if self.sched_ext.supported {
            out.push_str(&format!(
                "sched_ext : destekleniyor | durum={} | çalışan={} | scx_loader={}\n",
                self.sched_ext.state.as_deref().unwrap_or("?"),
                self.sched_ext.running_ops.as_deref().unwrap_or("-"),
                self.sched_ext.loader_service.as_deref().unwrap_or("-")
            ));
            if !self.sched_ext.tools.is_empty() {
                out.push_str(&format!(
                    "            kurulu scx araçları: {}\n",
                    self.sched_ext.tools.join(", ")
                ));
            }
        } else {
            out.push_str("sched_ext : desteklenmiyor\n");
        }

        out.push_str(&format!(
            "GameMode  : kurulu={} | servis={} | çalışıyor={} | MangoHud={} | Gamescope={}\n",
            if self.gamemode.installed {
                "evet"
            } else {
                "hayır"
            },
            self.gamemode.service.as_deref().unwrap_or("-"),
            if self.gamemode.running {
                "evet"
            } else {
                "hayır"
            },
            tool_summary(self, "mangohud"),
            tool_summary(self, "gamescope")
        ));
        out.push_str(&format!(
            "irqbalance: kurulu={} | servis={} | çalışıyor={}\n",
            if self.irqbalance.installed {
                "evet"
            } else {
                "hayır"
            },
            self.irqbalance.service.as_deref().unwrap_or("-"),
            if self.irqbalance.running {
                "evet"
            } else {
                "hayır"
            }
        ));
        if !self.system.steam_dirs.is_empty() {
            out.push_str(&format!(
                "Steam     : {}\n",
                self.system.steam_dirs.join(", ")
            ));
        }

        if !self.irqs.categories.is_empty() {
            out.push_str(&format!(
                "\nKesme özeti ({} satır):\n",
                self.irqs.total_lines
            ));
            for cat in &self.irqs.categories {
                out.push_str(&format!(
                    "  {:<15} {:>3} hat, {:>12} kesme\n",
                    cat.kind.label(),
                    cat.lines,
                    cat.total
                ));
            }
            if !self.irqs.notable.is_empty() {
                out.push_str("  Öne çıkan hatlar:\n");
                for l in &self.irqs.notable {
                    let kinds: Vec<&str> = l.kinds.iter().map(|k| k.label()).collect();
                    out.push_str(&format!(
                        "    IRQ {} [{}] {} — {}\n",
                        l.irq
                            .map(|n| n.to_string())
                            .unwrap_or_else(|| l.name.clone()),
                        kinds.join("+"),
                        l.total,
                        l.labels
                    ));
                }
            }
        }

        if !self.notes.is_empty() {
            out.push_str("\nBulgular:\n");
            for n in &self.notes {
                out.push_str(&format!("  - {}\n", n));
            }
        }
        if !self.bottleneck_guide.is_empty() {
            out.push_str("\nCPU mu GPU mu? Ölçüm planı:\n");
            for (i, step) in self.bottleneck_guide.iter().enumerate() {
                out.push_str(&format!("  {}. {}\n", i + 1, step));
            }
        }
        out.push_str(
            "\nBu rapor salt okunurdur; hiçbir ayar değiştirilmedi. 1. aşama kıyaslama: oyunmodu kiyasla.\n",
        );
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    static COUNTER: AtomicU32 = AtomicU32::new(0);

    fn temp_root(label: &str) -> PathBuf {
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "abrek-oyunmodu-discover-{}-{}-{}",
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

    fn fixture_roots(label: &str) -> (SystemRoots, PathBuf) {
        let base = temp_root(label);
        let sys = base.join("sys");
        let proc_root = base.join("proc");
        let etc = base.join("etc");
        for cpu in 0..4u32 {
            let d = sys.join(format!("devices/system/cpu/cpu{}", cpu));
            write(&d.join("topology/physical_package_id"), "0");
            write(&d.join("topology/core_id"), &(cpu / 2).to_string());
            write(
                &d.join("topology/thread_siblings_list"),
                if cpu < 2 { "0-1" } else { "2-3" },
            );
            write(&d.join("cpu_capacity"), "1024");
        }
        write(
            &sys.join("fs/cgroup/cgroup.controllers"),
            "cpuset cpu io memory\n",
        );
        write(&sys.join("kernel/sched_ext/state"), "disabled\n");
        let gpu = sys.join("bus/pci/devices/0000:00:0f.0");
        write(&gpu.join("class"), "0x030000\n");
        write(&gpu.join("vendor"), "0x15ad\n");
        write(&gpu.join("device"), "0x0405\n");
        write(&gpu.join("irq"), "16\n");
        write(&proc_root.join("interrupts"), "           CPU0       CPU1\n   16:          5     1000  IO-APIC  16-fasteoi   vmwgfx, snd_ens1371\n   57:        100        0  PCI-MSIX  0-edge   xhci_hcd\n");
        write(&proc_root.join("sys/kernel/osrelease"), "7.4.0-test\n");
        write(&proc_root.join("sys/kernel/hostname"), "testbox\n");
        write(
            &proc_root.join("cpuinfo"),
            "processor\t: 0\nmodel name\t: Test CPU 9000\n",
        );
        write(&proc_root.join("meminfo"), "MemTotal:       16777216 kB\n");
        write(&etc.join("os-release"), "PRETTY_NAME=\"Test Linux\"\n");
        (
            SystemRoots {
                sys,
                proc_root,
                etc,
                host_probes: false,
            },
            base,
        )
    }

    #[test]
    fn discovery_report_from_fixture() {
        let (roots, base) = fixture_roots("basic");
        let r = DiscoveryReport::collect_with(&roots);
        assert_eq!(r.stage, 0);
        assert!(r.readonly);
        assert_eq!(r.system.hostname, "testbox");
        assert_eq!(r.system.distro, "Test Linux");
        assert_eq!(r.system.kernel, "7.4.0-test");
        assert_eq!(r.system.cpu_model, "Test CPU 9000");
        assert_eq!(r.system.memory_total_kb, Some(16_777_216));
        assert_eq!(r.topology.logical_cpus, 4);
        assert_eq!(r.topology.physical_cores, 2);
        assert!(r.topology.smt_enabled);
        assert_eq!(r.gpus.len(), 1);
        assert_eq!(r.gpus[0].driver, None);
        assert!(r.cgroup.v2);
        assert!(r.cgroup.controllers.contains(&"cpuset".to_string()));
        assert!(r.sched_ext.supported);
        assert_eq!(r.sched_ext.state.as_deref(), Some("disabled"));
        assert!(r.irqs.gpu_lines().count() >= 1);
        assert!(r.notes.iter().any(|n| n.contains("Sanal GPU")));
        assert!(r
            .notes
            .iter()
            .any(|n| n.contains("GPU IRQ 16 paylaşılıyor")));
        assert!(r.bottleneck_guide.len() >= 5);

        let json = r.to_json_pretty();
        let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed["stage"], 0);
        assert_eq!(parsed["readonly"], true);
        assert_eq!(parsed["topology"]["logical_cpus"], 4);
        assert!(parsed["irqs"]["notable"].is_array());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn text_report_has_expected_sections() {
        let (roots, base) = fixture_roots("text");
        let text = DiscoveryReport::collect_with(&roots).format_text();
        assert!(text.contains("Keşif Raporu"));
        assert!(text.contains("Topoloji"));
        assert!(text.contains("SMT: açık"));
        assert!(!text.contains("P çekirdekleri"));
        assert!(text.contains("Çevrimiçi çekirdekler: 0-3"));
        assert!(text.contains("Test CPU 9000"));
        assert!(text.contains("sched_ext"));
        assert!(text.contains("Bulgular:"));
        assert!(text.contains("Ölçüm planı:"));
        assert!(text.contains("salt okunur"));
        assert!(text.contains("IRQ 16 [GPU+Ses]"));
        let _ = fs::remove_dir_all(&base);
    }
}
