//! 4. aşama — Gözlem (`olc`): salt okunur çalışma zamanı ölçümü.
//!
//! `/proc/stat`, `/proc/pressure/*`, `/proc/meminfo`, `/proc/loadavg`,
//! `/proc/interrupts` ve isteğe bağlı `/sys` (cpufreq, sıcaklık) kaynaklarından
//! örnekler alır; CPU meşguliyeti, iowait/steal, PSI duraklamaları, GPU IRQ hızı,
//! frekans ve sıcaklık özetini üretir. Hiçbir sistem ayarı değiştirilmez; istek
//! halinde rapor `$ABREK_STATE_DIR/oyunmodu/monitor/` altına arşivlenir.
//!
//! Bu rapor tek başına performans kazancı kanıtı değildir; kıyaslama için
//! `oyunmodu kiyasla` kullanılır.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use crate::core::paths;
use crate::oyunmodu::discover::SystemRoots;
use crate::oyunmodu::irq::{self, IrqKind};
use crate::oyunmodu::topology;
use crate::oyunmodu::OyunError;

pub const SCHEMA_VERSION: u32 = 1;
pub const MIN_INTERVAL_MS: u64 = 50;
pub const MAX_INTERVAL_MS: u64 = 60_000;
pub const DEFAULT_INTERVAL_MS: u64 = 500;
pub const DEFAULT_DURATION_S: f64 = 10.0;
pub const MAX_DURATION_S: f64 = 3600.0;
pub const MAX_SAMPLES: u64 = 60_000;
const MAX_IRQ_RATES: usize = 32;

fn err<T>(msg: impl Into<String>) -> Result<T, OyunError> {
    Err(OyunError(msg.into()))
}

pub fn validate_interval_ms(interval_ms: u64) -> Result<(), String> {
    if !(MIN_INTERVAL_MS..=MAX_INTERVAL_MS).contains(&interval_ms) {
        return Err(format!(
            "Örnekleme aralığı {MIN_INTERVAL_MS}-{MAX_INTERVAL_MS} ms arasında olmalı (verilen: {interval_ms})."
        ));
    }
    Ok(())
}

pub fn validate_duration_s(duration_s: f64) -> Result<(), String> {
    if !duration_s.is_finite() || duration_s <= 0.0 || duration_s > MAX_DURATION_S {
        return Err(format!(
            "Gözlem süresi 0'dan büyük ve en fazla {MAX_DURATION_S:.0} saniye olmalı (verilen: {duration_s})."
        ));
    }
    Ok(())
}

/// Süre ve aralığın birlikte makul örnek sayısı üretip üretmediğini doğrular.
pub fn validate_schedule(duration_s: f64, interval_ms: u64) -> Result<(), String> {
    validate_interval_ms(interval_ms)?;
    validate_duration_s(duration_s)?;
    let planned = (duration_s * 1000.0 / interval_ms as f64).ceil() as u64 + 1;
    if planned > MAX_SAMPLES {
        return Err(format!(
            "Planlanan örnek sayısı çok fazla ({planned} > {MAX_SAMPLES}); aralığı büyütün veya süreyi kısaltın."
        ));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Veri tipleri
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct PsiValues {
    pub avg10: f64,
    pub avg60: f64,
    pub avg300: f64,
    pub total_us: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct PsiLine {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub some: Option<PsiValues>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub full: Option<PsiValues>,
}

impl PsiLine {
    pub fn is_empty(&self) -> bool {
        self.some.is_none() && self.full.is_none()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MonitorSample {
    pub elapsed_s: f64,
    pub cpu_busy_pct: Option<f64>,
    pub cpu_iowait_pct: Option<f64>,
    pub cpu_steal_pct: Option<f64>,
    pub cpu_softirq_pct: Option<f64>,
    pub load1: Option<f64>,
    pub mem_available_mb: Option<f64>,
    pub mem_used_pct: Option<f64>,
    pub psi_cpu: Option<PsiLine>,
    pub psi_memory: Option<PsiLine>,
    pub psi_io: Option<PsiLine>,
    pub gpu_irq_per_s: Option<f64>,
    pub total_irq_per_s: Option<f64>,
    pub freq_avg_mhz: Option<f64>,
    pub temp_max_c: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct IrqRateSummary {
    pub irq: u32,
    pub labels: String,
    pub kinds: Vec<IrqKind>,
    pub delta: u64,
    pub per_s: f64,
    pub share_pct: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct PsiSummary {
    pub some_avg10_max: Option<f64>,
    pub some_stall_pct: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub full_avg10_max: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub full_stall_pct: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct MonitorSummary {
    pub samples: usize,
    pub duration_s: f64,
    pub cpu_busy_avg_pct: Option<f64>,
    pub cpu_busy_max_pct: Option<f64>,
    pub cpu_iowait_avg_pct: Option<f64>,
    pub cpu_steal_avg_pct: Option<f64>,
    pub cpu_softirq_avg_pct: Option<f64>,
    pub load1_avg: Option<f64>,
    pub mem_used_avg_pct: Option<f64>,
    pub mem_available_min_mb: Option<f64>,
    pub psi: BTreeMap<String, PsiSummary>,
    pub gpu_irq_per_s_avg: Option<f64>,
    pub gpu_irq_per_s_max: Option<f64>,
    pub total_irq_per_s_avg: Option<f64>,
    pub irq_rates: Vec<IrqRateSummary>,
    pub freq_avg_mhz: Option<f64>,
    pub temp_max_c: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MonitorReport {
    pub schema_version: u32,
    pub stage: u8,
    pub version: String,
    pub readonly: bool,
    pub label: Option<String>,
    pub started_at: String,
    pub finished_at: String,
    pub duration_s: f64,
    pub interval_ms: u64,
    pub command: Option<Vec<String>>,
    pub command_exit_code: Option<i32>,
    pub archive_path: Option<String>,
    pub samples: Vec<MonitorSample>,
    pub summary: MonitorSummary,
    pub warnings: Vec<String>,
}

impl MonitorReport {
    pub fn to_json_pretty(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_else(|_| "{}".to_string())
    }

    pub fn format_text(&self) -> String {
        let mut out = String::new();
        out.push_str("Oyunmodu 4. Aşama — Gözlem Raporu (salt okunur)\n");
        out.push_str(&format!(
            "Başlangıç: {} | Süre: {:.3} s | Örnek: {} | Aralık: {} ms\n",
            self.started_at, self.duration_s, self.summary.samples, self.interval_ms
        ));
        if let Some(label) = &self.label {
            out.push_str(&format!("Etiket: {label}\n"));
        }
        if let Some(cmd) = &self.command {
            out.push_str(&format!(
                "Komut: {} | çıkış kodu: {}\n",
                cmd.join(" "),
                self.command_exit_code
                    .map(|c| c.to_string())
                    .unwrap_or_else(|| "?".into())
            ));
        }
        if let Some(path) = &self.archive_path {
            out.push_str(&format!("Arşiv: {path}\n"));
        }
        let s = &self.summary;
        out.push_str("\nCPU:\n");
        out.push_str(&format!(
            "  Meşgul: ortalama {} | en yüksek {}\n",
            fmt_suffix(s.cpu_busy_avg_pct, "%"),
            fmt_suffix(s.cpu_busy_max_pct, "%")
        ));
        out.push_str(&format!(
            "  iowait: {} | steal: {} | softirq: {} | load1 ort.: {}\n",
            fmt_suffix(s.cpu_iowait_avg_pct, "%"),
            fmt_suffix(s.cpu_steal_avg_pct, "%"),
            fmt_suffix(s.cpu_softirq_avg_pct, "%"),
            fmt_f64(s.load1_avg, 2)
        ));
        out.push_str("\nBellek:\n");
        out.push_str(&format!(
            "  Kullanılan: ortalama {} | en düşük kullanılabilir: {}\n",
            fmt_suffix(s.mem_used_avg_pct, "%"),
            fmt_suffix(s.mem_available_min_mb, " MB")
        ));
        out.push_str("\nPSI (baskı / duraklama):\n");
        if s.psi.is_empty() {
            out.push_str("  (PSI verisi okunamadı)\n");
        } else {
            for (key, p) in &s.psi {
                out.push_str(&format!(
                    "  {:<6} some: duraklama {} / max avg10 {}",
                    key,
                    fmt_suffix(p.some_stall_pct, "%"),
                    fmt_f64(p.some_avg10_max, 2)
                ));
                if let Some(full) = p.full_stall_pct {
                    out.push_str(&format!(
                        " | full: duraklama {} / max avg10 {}",
                        fmt_suffix(Some(full), "%"),
                        fmt_f64(p.full_avg10_max, 2)
                    ));
                }
                out.push('\n');
            }
        }
        out.push_str("\nIRQ:\n");
        out.push_str(&format!(
            "  GPU IRQ: ort. {}/s | en yüksek {}/s | tüm sayısal IRQ ort. {}/s\n",
            fmt_f64(s.gpu_irq_per_s_avg, 1),
            fmt_f64(s.gpu_irq_per_s_max, 1),
            fmt_f64(s.total_irq_per_s_avg, 1)
        ));
        if s.irq_rates.is_empty() {
            out.push_str("  (IRQ hızı hesaplanamadı)\n");
        } else {
            out.push_str("  En yoğun hatlar:\n");
            for r in s.irq_rates.iter().take(8) {
                out.push_str(&format!(
                    "    IRQ {:<5} {:<28} {:>8.1}/s  (%{:.1})\n",
                    r.irq, r.labels, r.per_s, r.share_pct
                ));
            }
        }
        out.push_str("\nDonanım:\n");
        out.push_str(&format!(
            "  CPU frekans ort.: {} | en yüksek sıcaklık: {}\n",
            fmt_suffix(s.freq_avg_mhz, " MHz"),
            fmt_suffix(s.temp_max_c, " °C")
        ));
        if !self.warnings.is_empty() {
            out.push_str("\nUyarılar:\n");
            for w in &self.warnings {
                out.push_str(&format!("  - {w}\n"));
            }
        }
        out.push_str(
            "\nNot: Bu rapor salt okunurdur ve tek başına kazanç kanıtı değildir; \
             istatistiksel kıyaslama için `oyunmodu kiyasla` kullanılır.\n",
        );
        out
    }
}

fn fmt_f64(v: Option<f64>, precision: usize) -> String {
    match v {
        Some(x) => format!("{x:.precision$}"),
        None => "—".to_string(),
    }
}

fn fmt_suffix(v: Option<f64>, suffix: &str) -> String {
    match v {
        Some(x) => format!("{x:.1}{suffix}"),
        None => "—".to_string(),
    }
}

// ---------------------------------------------------------------------------
// Ham okuyucular
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct CpuCounters {
    user: u64,
    nice: u64,
    system: u64,
    idle: u64,
    iowait: u64,
    irq: u64,
    softirq: u64,
    steal: u64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct CpuDelta {
    busy_pct: f64,
    iowait_pct: f64,
    steal_pct: f64,
    softirq_pct: f64,
}

fn parse_cpu_line(line: &str) -> Option<CpuCounters> {
    let mut tokens = line.split_whitespace();
    if tokens.next()? != "cpu" {
        return None;
    }
    let nums: Vec<u64> = tokens
        .take(8)
        .map(|t| t.parse::<u64>().ok())
        .collect::<Option<Vec<u64>>>()?;
    if nums.len() < 4 {
        return None;
    }
    let get = |i: usize| nums.get(i).copied().unwrap_or(0);
    Some(CpuCounters {
        user: get(0),
        nice: get(1),
        system: get(2),
        idle: get(3),
        iowait: get(4),
        irq: get(5),
        softirq: get(6),
        steal: get(7),
    })
}

fn read_cpu_counters(proc_root: &Path) -> Option<CpuCounters> {
    let text = fs::read_to_string(proc_root.join("stat")).ok()?;
    for line in text.lines() {
        if line.starts_with("cpu ") || line.starts_with("cpu\t") {
            return parse_cpu_line(line);
        }
    }
    None
}

fn cpu_delta(prev: CpuCounters, cur: CpuCounters) -> Option<CpuDelta> {
    let fields = [
        (prev.user, cur.user),
        (prev.nice, cur.nice),
        (prev.system, cur.system),
        (prev.idle, cur.idle),
        (prev.iowait, cur.iowait),
        (prev.irq, cur.irq),
        (prev.softirq, cur.softirq),
        (prev.steal, cur.steal),
    ];
    let mut deltas = [0u64; 8];
    for (i, (p, c)) in fields.iter().copied().enumerate() {
        deltas[i] = c.checked_sub(p)?;
    }
    let total: u64 = deltas.iter().sum();
    if total == 0 {
        return None;
    }
    let idle = deltas[3].saturating_add(deltas[4]);
    let busy = total.saturating_sub(idle);
    let pct = |v: u64| v as f64 * 100.0 / total as f64;
    Some(CpuDelta {
        busy_pct: pct(busy),
        iowait_pct: pct(deltas[4]),
        steal_pct: pct(deltas[7]),
        softirq_pct: pct(deltas[6]),
    })
}

fn parse_psi(text: &str) -> PsiLine {
    let mut line = PsiLine::default();
    for raw in text.lines() {
        let mut tokens = raw.split_whitespace();
        let Some(kind) = tokens.next() else {
            continue;
        };
        let mut avg10 = None;
        let mut avg60 = None;
        let mut avg300 = None;
        let mut total_us = None;
        for token in tokens {
            let Some((k, v)) = token.split_once('=') else {
                continue;
            };
            match k {
                "avg10" => avg10 = v.parse::<f64>().ok(),
                "avg60" => avg60 = v.parse::<f64>().ok(),
                "avg300" => avg300 = v.parse::<f64>().ok(),
                "total" => total_us = v.parse::<u64>().ok(),
                _ => {}
            }
        }
        let Some(total_us) = total_us else {
            continue;
        };
        let vals = PsiValues {
            avg10: avg10.unwrap_or(0.0),
            avg60: avg60.unwrap_or(0.0),
            avg300: avg300.unwrap_or(0.0),
            total_us,
        };
        match kind {
            "some" => line.some = Some(vals),
            "full" => line.full = Some(vals),
            _ => {}
        }
    }
    line
}

fn read_psi(proc_root: &Path, resource: &str) -> Option<PsiLine> {
    let text = fs::read_to_string(proc_root.join("pressure").join(resource)).ok()?;
    let line = parse_psi(&text);
    if line.is_empty() {
        None
    } else {
        Some(line)
    }
}

#[derive(Debug, Clone, Copy)]
struct MemInfo {
    total_kb: u64,
    available_kb: u64,
}

fn parse_meminfo(text: &str) -> Option<MemInfo> {
    let mut total = None;
    let mut available = None;
    let mut free = None;
    for line in text.lines() {
        let Some((key, rest)) = line.split_once(':') else {
            continue;
        };
        let kb = rest
            .split_whitespace()
            .next()
            .and_then(|v| v.parse::<u64>().ok());
        match key.trim() {
            "MemTotal" => total = kb,
            "MemAvailable" => available = kb,
            "MemFree" => free = kb,
            _ => {}
        }
    }
    let total = total?;
    if total == 0 {
        return None;
    }
    Some(MemInfo {
        total_kb: total,
        available_kb: available.or(free).unwrap_or(0).min(total),
    })
}

fn read_meminfo(proc_root: &Path) -> Option<MemInfo> {
    let text = fs::read_to_string(proc_root.join("meminfo")).ok()?;
    parse_meminfo(&text)
}

fn parse_loadavg(text: &str) -> Option<(f64, f64, f64)> {
    let mut tokens = text.split_whitespace();
    let a = tokens.next()?.parse::<f64>().ok()?;
    let b = tokens.next()?.parse::<f64>().ok()?;
    let c = tokens.next()?.parse::<f64>().ok()?;
    Some((a, b, c))
}

#[derive(Debug, Clone)]
struct IrqCountInfo {
    labels: String,
    kinds: Vec<IrqKind>,
    count: u64,
}

#[derive(Debug, Clone, Default)]
struct IrqRaw {
    gpu_total: u64,
    total_numeric: u64,
    lines: BTreeMap<u32, IrqCountInfo>,
}

fn read_irq_raw(roots: &SystemRoots) -> Option<IrqRaw> {
    let text = fs::read_to_string(roots.proc_root.join("interrupts")).ok()?;
    let pci = irq::scan_pci(&roots.sys);
    let parsed = irq::parse_proc_interrupts(&text, &pci);
    if parsed.is_empty() {
        return None;
    }
    let mut raw = IrqRaw::default();
    for line in parsed {
        let Some(num) = line.irq else {
            continue;
        };
        raw.total_numeric = raw.total_numeric.saturating_add(line.total);
        if line.kinds.contains(&IrqKind::Gpu) {
            raw.gpu_total = raw.gpu_total.saturating_add(line.total);
        }
        raw.lines.insert(
            num,
            IrqCountInfo {
                labels: line.labels,
                kinds: line.kinds,
                count: line.total,
            },
        );
    }
    if raw.lines.is_empty() {
        None
    } else {
        Some(raw)
    }
}

fn read_freq_avg_mhz(roots: &SystemRoots, online: &[u32]) -> Option<f64> {
    let mut sum = 0.0;
    let mut n = 0usize;
    for cpu in online {
        let base = roots
            .sys
            .join("devices/system/cpu")
            .join(format!("cpu{cpu}/cpufreq"));
        let mut khz = None;
        for file in ["scaling_cur_freq", "cpuinfo_cur_freq"] {
            if let Ok(raw) = fs::read_to_string(base.join(file)) {
                if let Ok(v) = raw.trim().parse::<u64>() {
                    if v > 0 {
                        khz = Some(v);
                        break;
                    }
                }
            }
        }
        if let Some(v) = khz {
            sum += v as f64 / 1000.0;
            n += 1;
        }
    }
    if n > 0 {
        Some(sum / n as f64)
    } else {
        None
    }
}

fn plausible_temp_mc(raw: i64) -> Option<f64> {
    if (-20_000..=150_000).contains(&raw) {
        Some(raw as f64 / 1000.0)
    } else {
        None
    }
}

fn read_temp_max_c(roots: &SystemRoots) -> Option<f64> {
    let mut temps: Vec<f64> = Vec::new();
    let thermal = roots.sys.join("class/thermal");
    if let Ok(rd) = fs::read_dir(&thermal) {
        for entry in rd.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if !name.starts_with("thermal_zone") {
                continue;
            }
            if let Ok(raw) = fs::read_to_string(entry.path().join("temp")) {
                if let Ok(v) = raw.trim().parse::<i64>() {
                    if let Some(c) = plausible_temp_mc(v) {
                        temps.push(c);
                    }
                }
            }
        }
    }
    let hwmon = roots.sys.join("class/hwmon");
    if let Ok(rd) = fs::read_dir(&hwmon) {
        for entry in rd.flatten() {
            let Ok(files) = fs::read_dir(entry.path()) else {
                continue;
            };
            for file in files.flatten() {
                let name = file.file_name();
                let name = name.to_string_lossy();
                if !(name.starts_with("temp") && name.ends_with("_input")) {
                    continue;
                }
                if let Ok(raw) = fs::read_to_string(file.path()) {
                    if let Ok(v) = raw.trim().parse::<i64>() {
                        if let Some(c) = plausible_temp_mc(v) {
                            temps.push(c);
                        }
                    }
                }
            }
        }
    }
    temps.into_iter().reduce(f64::max)
}

// ---------------------------------------------------------------------------
// Toplayıcı
// ---------------------------------------------------------------------------

pub struct Monitor {
    roots: SystemRoots,
    interval_ms: u64,
    label: Option<String>,
    command: Option<Vec<String>>,
    started_at: String,
    online_cpus: Vec<u32>,
    last_cpu: Option<(f64, CpuCounters)>,
    last_irq: Option<(f64, IrqRaw)>,
    first_irq: Option<(f64, IrqRaw)>,
    prev_elapsed: Option<f64>,
    samples: Vec<MonitorSample>,
    warnings: BTreeSet<String>,
}

impl Monitor {
    pub fn new(
        roots: SystemRoots,
        interval_ms: u64,
        label: Option<String>,
        command: Option<Vec<String>>,
    ) -> Self {
        let online_cpus = topology::from_sysfs(&roots.sys).online_cpus;
        Self {
            roots,
            interval_ms,
            label,
            command,
            started_at: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
            online_cpus,
            last_cpu: None,
            last_irq: None,
            first_irq: None,
            prev_elapsed: None,
            samples: Vec::new(),
            warnings: BTreeSet::new(),
        }
    }

    /// `elapsed_s` anındaki örneği okur. İlk örnekte fark gerektiren alanlar
    /// (`None`) olur; sonraki örnekler önceki örneğe göre hız/yüzde hesaplar.
    pub fn sample(&mut self, elapsed_s: f64) {
        let t = elapsed_s.max(self.prev_elapsed.unwrap_or(0.0));
        self.prev_elapsed = Some(t);

        let cpu = read_cpu_counters(&self.roots.proc_root);
        let (cpu_busy_pct, cpu_iowait_pct, cpu_steal_pct, cpu_softirq_pct) =
            match (self.last_cpu, cpu) {
                (Some((prev_t, prev)), Some(cur)) if t > prev_t => match cpu_delta(prev, cur) {
                    Some(d) => (
                        Some(d.busy_pct),
                        Some(d.iowait_pct),
                        Some(d.steal_pct),
                        Some(d.softirq_pct),
                    ),
                    None => (None, None, None, None),
                },
                _ => (None, None, None, None),
            };
        if let Some(cur) = cpu {
            self.last_cpu = Some((t, cur));
        } else {
            self.warnings
                .insert("CPU sayaçları okunamadı (/proc/stat).".to_string());
        }

        let load1 = fs::read_to_string(self.roots.proc_root.join("loadavg"))
            .ok()
            .and_then(|text| parse_loadavg(&text))
            .map(|(a, _, _)| a);

        let meminfo = read_meminfo(&self.roots.proc_root);
        if meminfo.is_none() {
            self.warnings
                .insert("Bellek bilgisi okunamadı (/proc/meminfo).".to_string());
        }
        let mem_available_mb = meminfo.map(|m| m.available_kb as f64 / 1024.0);
        let mem_used_pct = meminfo.map(|m| {
            (m.total_kb.saturating_sub(m.available_kb)) as f64 * 100.0 / m.total_kb as f64
        });

        let psi_cpu = read_psi(&self.roots.proc_root, "cpu");
        let psi_memory = read_psi(&self.roots.proc_root, "memory");
        let psi_io = read_psi(&self.roots.proc_root, "io");
        if psi_cpu.is_none() && psi_memory.is_none() && psi_io.is_none() {
            self.warnings
                .insert("PSI arayüzü okunamadı (/proc/pressure/*).".to_string());
        }

        let irq = read_irq_raw(&self.roots);
        let (gpu_irq_per_s, total_irq_per_s) = match (&self.last_irq, &irq) {
            (Some((prev_t, prev)), Some(cur)) if t > *prev_t => {
                let dt = t - *prev_t;
                let gpu = cur.gpu_total.saturating_sub(prev.gpu_total) as f64 / dt;
                let total = cur.total_numeric.saturating_sub(prev.total_numeric) as f64 / dt;
                (Some(gpu), Some(total))
            }
            _ => (None, None),
        };
        if let Some(cur) = irq {
            if self.first_irq.is_none() {
                self.first_irq = Some((t, cur.clone()));
            }
            self.last_irq = Some((t, cur));
        } else {
            self.warnings
                .insert("Kesme sayaçları okunamadı (/proc/interrupts).".to_string());
        }

        let freq_avg_mhz = read_freq_avg_mhz(&self.roots, &self.online_cpus);
        let temp_max_c = read_temp_max_c(&self.roots);

        self.samples.push(MonitorSample {
            elapsed_s: t,
            cpu_busy_pct,
            cpu_iowait_pct,
            cpu_steal_pct,
            cpu_softirq_pct,
            load1,
            mem_available_mb,
            mem_used_pct,
            psi_cpu,
            psi_memory,
            psi_io,
            gpu_irq_per_s,
            total_irq_per_s,
            freq_avg_mhz,
            temp_max_c,
        });
    }

    pub fn finish(self, command_exit_code: Option<i32>) -> MonitorReport {
        let duration_s = self.samples.last().map(|s| s.elapsed_s).unwrap_or(0.0);
        let summary = summarize(
            &self.samples,
            self.first_irq.as_ref(),
            self.last_irq.as_ref(),
        );
        MonitorReport {
            schema_version: SCHEMA_VERSION,
            stage: 4,
            version: env!("CARGO_PKG_VERSION").to_string(),
            readonly: true,
            label: self.label,
            started_at: self.started_at,
            finished_at: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
            duration_s,
            interval_ms: self.interval_ms,
            command: self.command,
            command_exit_code,
            archive_path: None,
            samples: self.samples,
            summary,
            warnings: self.warnings.into_iter().collect(),
        }
    }
}

fn weighted_avg<F>(samples: &[MonitorSample], value: F) -> Option<f64>
where
    F: Fn(&MonitorSample) -> Option<f64>,
{
    let mut weighted_sum = 0.0;
    let mut weight_total = 0.0;
    for pair in samples.windows(2) {
        let dt = pair[1].elapsed_s - pair[0].elapsed_s;
        if dt <= 0.0 {
            continue;
        }
        if let Some(v) = value(&pair[1]) {
            weighted_sum += v * dt;
            weight_total += dt;
        }
    }
    if weight_total > 0.0 {
        return Some(weighted_sum / weight_total);
    }
    let vals: Vec<f64> = samples.iter().filter_map(value).collect();
    if vals.is_empty() {
        None
    } else {
        Some(vals.iter().sum::<f64>() / vals.len() as f64)
    }
}

fn max_opt<F>(samples: &[MonitorSample], value: F) -> Option<f64>
where
    F: Fn(&MonitorSample) -> Option<f64>,
{
    samples.iter().filter_map(value).reduce(f64::max)
}

fn psi_summary(
    samples: &[MonitorSample],
    get: impl Fn(&MonitorSample) -> Option<&PsiLine> + Copy,
) -> Option<PsiSummary> {
    let lines: Vec<&PsiLine> = samples.iter().filter_map(get).collect();
    if lines.is_empty() {
        return None;
    }
    let some_avg10_max = lines
        .iter()
        .filter_map(|l| l.some.as_ref().map(|v| v.avg10))
        .reduce(f64::max);
    let full_avg10_max = lines
        .iter()
        .filter_map(|l| l.full.as_ref().map(|v| v.avg10))
        .reduce(f64::max);
    let stall = |full: bool| -> Option<f64> {
        let mut first: Option<(f64, u64)> = None;
        let mut last: Option<(f64, u64)> = None;
        for s in samples {
            let Some(line) = get(s) else {
                continue;
            };
            let vals = if full {
                line.full.as_ref()
            } else {
                line.some.as_ref()
            };
            if let Some(v) = vals {
                if first.is_none() {
                    first = Some((s.elapsed_s, v.total_us));
                }
                last = Some((s.elapsed_s, v.total_us));
            }
        }
        match (first, last) {
            (Some((t0, v0)), Some((t1, v1))) if t1 > t0 && v1 >= v0 => {
                let pct = (v1 - v0) as f64 / ((t1 - t0) * 1_000_000.0) * 100.0;
                Some(pct.clamp(0.0, 100.0))
            }
            _ => None,
        }
    };
    Some(PsiSummary {
        some_avg10_max,
        some_stall_pct: stall(false),
        full_avg10_max,
        full_stall_pct: stall(true),
    })
}

fn summarize(
    samples: &[MonitorSample],
    first_irq: Option<&(f64, IrqRaw)>,
    last_irq: Option<&(f64, IrqRaw)>,
) -> MonitorSummary {
    let duration_s = samples.last().map(|s| s.elapsed_s).unwrap_or(0.0);
    let mut psi = BTreeMap::new();
    if let Some(s) = psi_summary(samples, |x| x.psi_cpu.as_ref()) {
        psi.insert("cpu".to_string(), s);
    }
    if let Some(s) = psi_summary(samples, |x| x.psi_memory.as_ref()) {
        psi.insert("memory".to_string(), s);
    }
    if let Some(s) = psi_summary(samples, |x| x.psi_io.as_ref()) {
        psi.insert("io".to_string(), s);
    }

    let mut irq_rates = Vec::new();
    if let (Some((t0, first)), Some((t1, last))) = (first_irq, last_irq) {
        if t1 > t0 {
            let dt = t1 - t0;
            let total_delta: u64 = last
                .lines
                .iter()
                .filter_map(|(irq, info)| {
                    first
                        .lines
                        .get(irq)
                        .map(|f| info.count.saturating_sub(f.count))
                })
                .sum();
            for (irq, info) in &last.lines {
                let Some(prev) = first.lines.get(irq) else {
                    continue;
                };
                let delta = info.count.saturating_sub(prev.count);
                if delta == 0 {
                    continue;
                }
                let per_s = delta as f64 / dt;
                let share_pct = if total_delta > 0 {
                    delta as f64 * 100.0 / total_delta as f64
                } else {
                    0.0
                };
                irq_rates.push(IrqRateSummary {
                    irq: *irq,
                    labels: info.labels.clone(),
                    kinds: info.kinds.clone(),
                    delta,
                    per_s,
                    share_pct,
                });
            }
            irq_rates.sort_by(|a, b| b.per_s.total_cmp(&a.per_s).then_with(|| a.irq.cmp(&b.irq)));
            irq_rates.truncate(MAX_IRQ_RATES);
        }
    }

    MonitorSummary {
        samples: samples.len(),
        duration_s,
        cpu_busy_avg_pct: weighted_avg(samples, |s| s.cpu_busy_pct),
        cpu_busy_max_pct: max_opt(samples, |s| s.cpu_busy_pct),
        cpu_iowait_avg_pct: weighted_avg(samples, |s| s.cpu_iowait_pct),
        cpu_steal_avg_pct: weighted_avg(samples, |s| s.cpu_steal_pct),
        cpu_softirq_avg_pct: weighted_avg(samples, |s| s.cpu_softirq_pct),
        load1_avg: weighted_avg(samples, |s| s.load1),
        mem_used_avg_pct: weighted_avg(samples, |s| s.mem_used_pct),
        mem_available_min_mb: samples
            .iter()
            .filter_map(|s| s.mem_available_mb)
            .reduce(f64::min),
        psi,
        gpu_irq_per_s_avg: weighted_avg(samples, |s| s.gpu_irq_per_s),
        gpu_irq_per_s_max: max_opt(samples, |s| s.gpu_irq_per_s),
        total_irq_per_s_avg: weighted_avg(samples, |s| s.total_irq_per_s),
        irq_rates,
        freq_avg_mhz: weighted_avg(samples, |s| s.freq_avg_mhz),
        temp_max_c: max_opt(samples, |s| s.temp_max_c),
    }
}

// ---------------------------------------------------------------------------
// Arşiv
// ---------------------------------------------------------------------------

pub fn monitor_root() -> PathBuf {
    paths::state_dir().join("oyunmodu").join("monitor")
}

/// Raporu durum dizinine atomik olarak yazar ve `archive_path` alanı
/// doldurulmuş raporu geri döndürür.
pub fn save_report(mut report: MonitorReport) -> Result<MonitorReport, OyunError> {
    let root = monitor_root();
    fs::create_dir_all(&root)
        .map_err(|e| OyunError(format!("Gözlem arşiv dizini oluşturulamadı: {e}")))?;
    let stamp = chrono::Utc::now().format("%Y%m%d-%H%M%S").to_string();
    for n in 1..=999u32 {
        let id = if n == 1 {
            format!("{stamp}-{}", std::process::id())
        } else {
            format!("{stamp}-{}-{n}", std::process::id())
        };
        let path = root.join(format!("{id}.json"));
        if path.exists() {
            continue;
        }
        report.archive_path = Some(path.to_string_lossy().to_string());
        let json = serde_json::to_string_pretty(&report)
            .map_err(|e| OyunError(format!("Gözlem raporu serileştirilemedi: {e}")))?;
        let tmp = root.join(format!(".{id}.tmp-{}", std::process::id()));
        if let Err(e) = fs::write(&tmp, format!("{json}\n")) {
            let _ = fs::remove_file(&tmp);
            return err(format!("Gözlem raporu yazılamadı: {e}"));
        }
        if let Err(e) = fs::rename(&tmp, &path) {
            let _ = fs::remove_file(&tmp);
            return err(format!("Gözlem raporu kaydedilemedi: {e}"));
        }
        return Ok(report);
    }
    err("Gözlem raporu için benzersiz dosya adı üretilemedi.")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::{EnvGuard, TEST_ENV_LOCK};
    use std::sync::atomic::{AtomicU32, Ordering};

    static COUNTER: AtomicU32 = AtomicU32::new(0);

    fn temp_dir(label: &str) -> PathBuf {
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "abrek-oyunmodu-monitor-{}-{}-{}",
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

    fn fixture(dir: &Path) -> SystemRoots {
        let sys = dir.join("sys");
        let proc_root = dir.join("proc");
        write(&sys.join("devices/system/cpu/online"), "0-1\n");
        for cpu in [0, 1] {
            let base = sys.join(format!("devices/system/cpu/cpu{cpu}"));
            write(&base.join("topology/physical_package_id"), "0");
            write(&base.join("topology/core_id"), &cpu.to_string());
            write(
                &base.join("topology/thread_siblings_list"),
                &cpu.to_string(),
            );
            write(&base.join("cpufreq/scaling_cur_freq"), "2000000\n");
        }
        write(&sys.join("class/thermal/thermal_zone0/temp"), "45000\n");
        write(&proc_root.join("stat"), &stat_text(100, 850));
        write(
            &proc_root.join("pressure/cpu"),
            "some avg10=1.00 avg60=0.50 avg300=0.10 total=100000\n",
        );
        write(
            &proc_root.join("pressure/memory"),
            "some avg10=2.00 avg60=1.00 avg300=0.50 total=200000\n\
             full avg10=0.50 avg60=0.25 avg300=0.10 total=50000\n",
        );
        write(
            &proc_root.join("pressure/io"),
            "some avg10=3.00 avg60=1.50 avg300=0.75 total=300000\n\
             full avg10=1.00 avg60=0.50 avg300=0.25 total=100000\n",
        );
        write(
            &proc_root.join("meminfo"),
            "MemTotal:       1000 kB\nMemFree:         100 kB\nMemAvailable:    250 kB\n",
        );
        write(&proc_root.join("loadavg"), "0.50 0.40 0.30 1/100 1234\n");
        write(
            &proc_root.join("interrupts"),
            "           CPU0       CPU1\n\
             16:          10          0   PCI-MSI 1-edge      vmwgfx\n\
             18:           5          5   PCI-MSI 2-edge      nvme0q0\n",
        );
        SystemRoots {
            sys,
            proc_root,
            etc: dir.join("etc"),
            host_probes: false,
        }
    }

    fn stat_text(user: u64, idle: u64) -> String {
        format!("cpu  {user} 0 50 {idle} 0 0 0 0 0 0\ncpu0 {user} 0 50 {idle} 0 0 0 0 0 0\n")
    }

    #[test]
    fn parses_proc_files_and_computes_delta() {
        let tmp = temp_dir("parse");
        let roots = fixture(&tmp);
        let mut mon = Monitor::new(roots.clone(), 500, Some("test".into()), None);
        mon.sample(0.0);
        // 1 saniyede: toplam 200 jiffy arttı, idle 100 arttı -> meşgul %50.
        write(&roots.proc_root.join("stat"), &stat_text(200, 950));
        write(
            &roots.proc_root.join("pressure/cpu"),
            "some avg10=5.00 avg60=0.50 avg300=0.10 total=600000\n",
        );
        write(
            &roots.proc_root.join("pressure/memory"),
            "some avg10=2.00 avg60=1.00 avg300=0.50 total=400000\n\
             full avg10=0.50 avg60=0.25 avg300=0.10 total=100000\n",
        );
        write(
            &roots.proc_root.join("interrupts"),
            "           CPU0       CPU1\n\
             16:          30          0   PCI-MSI 1-edge      vmwgfx\n\
             18:          15          10   PCI-MSI 2-edge      nvme0q0\n",
        );
        mon.sample(1.0);
        let report = mon.finish(None);
        assert_eq!(report.stage, 4);
        assert!(report.readonly);
        assert_eq!(report.schema_version, SCHEMA_VERSION);
        assert_eq!(report.samples.len(), 2);
        let s0 = &report.samples[0];
        assert!(s0.cpu_busy_pct.is_none());
        assert_eq!(s0.mem_used_pct, Some(75.0));
        assert_eq!(s0.freq_avg_mhz, Some(2000.0));
        assert_eq!(s0.temp_max_c, Some(45.0));
        let s1 = &report.samples[1];
        assert!((s1.cpu_busy_pct.unwrap() - 50.0).abs() < 1e-9);
        assert!((s1.cpu_iowait_pct.unwrap()).abs() < 1e-9);
        assert!((s1.gpu_irq_per_s.unwrap() - 20.0).abs() < 1e-9);
        assert!((s1.total_irq_per_s.unwrap() - 35.0).abs() < 1e-9);
        let sum = &report.summary;
        assert_eq!(sum.samples, 2);
        assert!((sum.cpu_busy_avg_pct.unwrap() - 50.0).abs() < 1e-9);
        assert!((sum.cpu_busy_max_pct.unwrap() - 50.0).abs() < 1e-9);
        assert!((sum.mem_used_avg_pct.unwrap() - 75.0).abs() < 1e-9);
        assert_eq!(sum.mem_available_min_mb, Some(250.0 / 1024.0));
        assert!((sum.gpu_irq_per_s_avg.unwrap() - 20.0).abs() < 1e-9);
        assert!((sum.gpu_irq_per_s_max.unwrap() - 20.0).abs() < 1e-9);
        assert_eq!(sum.temp_max_c, Some(45.0));
        let cpu_psi = sum.psi.get("cpu").expect("cpu psi");
        assert!((cpu_psi.some_stall_pct.unwrap() - 50.0).abs() < 1e-9);
        assert_eq!(cpu_psi.some_avg10_max, Some(5.0));
        assert!(cpu_psi.full_stall_pct.is_none());
        let mem_psi = sum.psi.get("memory").unwrap();
        assert!((mem_psi.some_stall_pct.unwrap() - 20.0).abs() < 1e-9);
        assert!((mem_psi.full_stall_pct.unwrap() - 5.0).abs() < 1e-9);
        assert_eq!(sum.irq_rates.len(), 2);
        assert_eq!(sum.irq_rates[0].irq, 16);
        assert!((sum.irq_rates[0].per_s - 20.0).abs() < 1e-9);
        assert!((sum.irq_rates[0].share_pct - 20.0 / 35.0 * 100.0).abs() < 1e-9);

        let text = report.format_text();
        for needle in [
            "4. Aşama",
            "salt okunur",
            "Meşgul",
            "GPU IRQ",
            "PSI",
            "kiyasla",
        ] {
            assert!(text.contains(needle), "{needle} yok:\n{text}");
        }
        let json = report.to_json_pretty();
        let back: MonitorReport = serde_json::from_str(&json).unwrap();
        assert_eq!(back.summary.samples, 2);
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn missing_sources_are_reported_as_warnings_not_panics() {
        let tmp = temp_dir("missing");
        let dir = tmp.join("empty");
        let roots = SystemRoots {
            sys: dir.join("sys"),
            proc_root: dir.join("proc"),
            etc: dir.join("etc"),
            host_probes: false,
        };
        let mut mon = Monitor::new(roots, 250, None, None);
        mon.sample(0.0);
        mon.sample(0.25);
        let report = mon.finish(Some(3));
        assert_eq!(report.samples.len(), 2);
        assert_eq!(report.command_exit_code, Some(3));
        assert!(report.summary.cpu_busy_avg_pct.is_none());
        assert!(report.summary.psi.is_empty());
        assert!(report.warnings.iter().any(|w| w.contains("/proc/stat")));
        assert!(report
            .warnings
            .iter()
            .any(|w| w.contains("/proc/interrupts")));
        let text = report.format_text();
        assert!(text.contains("okunamadı"), "{text}");
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn psi_parser_handles_some_and_full() {
        let line = parse_psi(
            "some avg10=1.50 avg60=2.25 avg300=3.00 total=12345\n\
             full avg10=0.25 avg60=0.50 avg300=0.75 total=678\n",
        );
        assert_eq!(line.some.as_ref().unwrap().avg10, 1.5);
        assert_eq!(line.some.as_ref().unwrap().total_us, 12345);
        assert_eq!(line.full.as_ref().unwrap().avg300, 0.75);
        assert_eq!(line.full.as_ref().unwrap().total_us, 678);
        assert!(parse_psi("bozuk satır").is_empty());
    }

    #[test]
    fn schedule_validation_rejects_bad_values() {
        assert!(validate_schedule(10.0, 500).is_ok());
        assert!(validate_interval_ms(49).is_err());
        assert!(validate_interval_ms(60_001).is_err());
        assert!(validate_duration_s(0.0).is_err());
        assert!(validate_duration_s(f64::NAN).is_err());
        assert!(validate_duration_s(3601.0).is_err());
        assert!(validate_schedule(3600.0, 50).is_err());
    }

    #[test]
    fn save_report_writes_archive_under_state_dir() {
        let _lock = TEST_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let tmp = temp_dir("save");
        let _guard = EnvGuard::set(&[("ABREK_STATE_DIR", tmp.to_string_lossy().to_string())]);
        let roots = fixture(&tmp.join("fixture"));
        let mut mon = Monitor::new(roots, 500, Some("etiket".into()), None);
        mon.sample(0.0);
        let report = mon.finish(None);
        let saved = save_report(report).unwrap();
        let path = PathBuf::from(saved.archive_path.clone().expect("arşiv yolu"));
        assert!(path.starts_with(monitor_root()));
        let text = fs::read_to_string(&path).unwrap();
        let loaded: MonitorReport = serde_json::from_str(&text).unwrap();
        assert_eq!(loaded.label.as_deref(), Some("etiket"));
        assert_eq!(loaded.archive_path, saved.archive_path);
        assert!(saved.format_text().contains("Arşiv: "));
        // İkinci kayıt aynı saniyede farklı dosya adı alır.
        let second = save_report(loaded).unwrap();
        assert_ne!(second.archive_path, saved.archive_path);
        let _ = fs::remove_dir_all(&tmp);
    }
}
