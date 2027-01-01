//! Sistem sağlık denetimi (Doctor) — CLI ve Doctor sekmesi için ortak çekirdek.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::core::gameopt::{self as go, Status};
use crate::core::privops::{find_helper, pkexec_path};

pub const LEGACY_SUDOERS: &str = "/etc/sudoers.d/90-abrek-optimizer";
pub const ABREK_SYSCTL_CONF: &str = "/etc/sysctl.d/99-abrekoptimizer.conf";
pub const ABREK_SYSCTL_BAK: &str = "/etc/sysctl.d/99-abrekoptimizer.bak";

const SYSCTL_LINE_PATTERN: &str = r"^\s*#|^\s*$|^\s*[A-Za-z0-9_-]+(?:\.[A-Za-z0-9_-]+)*\s*=\s*\S+";

fn now_secs() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

fn default_created_at() -> f64 {
    now_secs()
}

fn default_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

/// Tek bir denetim sonucu.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DoctorCheck {
    pub id: String,
    pub title: String,
    /// ok | info | warn | error
    pub status: String,
    pub detail: String,
    #[serde(default)]
    pub hint: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Summary {
    pub ok: usize,
    pub info: usize,
    pub warn: usize,
    pub error: usize,
}

/// Doctor raporu.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DoctorReport {
    #[serde(default = "default_created_at")]
    pub created_at: f64,
    #[serde(default = "default_version")]
    pub version: String,
    #[serde(default)]
    pub kernel: String,
    #[serde(default)]
    pub checks: Vec<DoctorCheck>,
}

impl Default for DoctorReport {
    fn default() -> Self {
        Self {
            created_at: now_secs(),
            version: env!("CARGO_PKG_VERSION").to_string(),
            kernel: String::new(),
            checks: Vec::new(),
        }
    }
}

/// Geriye uyumluluk takma adı.
pub type Report = DoctorReport;
/// Geriye uyumluluk takma adı.
pub type Check = DoctorCheck;

impl DoctorReport {
    pub fn count(&self, status: &str) -> usize {
        self.checks.iter().filter(|c| c.status == status).count()
    }
    pub fn ok_count(&self) -> usize {
        self.count("ok")
    }
    pub fn info_count(&self) -> usize {
        self.count("info")
    }
    pub fn warn_count(&self) -> usize {
        self.count("warn")
    }
    pub fn error_count(&self) -> usize {
        self.count("error")
    }
    pub fn healthy(&self) -> bool {
        self.error_count() == 0
    }
    pub fn summary(&self) -> Summary {
        Summary {
            ok: self.ok_count(),
            info: self.info_count(),
            warn: self.warn_count(),
            error: self.error_count(),
        }
    }

    /// Python `DoctorReport.to_dict()` ile aynı JSON şekli.
    pub fn to_dict(&self) -> serde_json::Value {
        let summary = self.summary();
        serde_json::json!({
            "created_at": self.created_at,
            "version": self.version,
            "kernel": self.kernel,
            "healthy": self.healthy(),
            "summary": {
                "ok": summary.ok,
                "info": summary.info,
                "warn": summary.warn,
                "error": summary.error,
            },
            "checks": self.checks,
        })
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(&self.to_dict()).unwrap_or_else(|_| "{}".into())
    }

    pub fn format_text(&self) -> String {
        let icon = |status: &str| match status {
            "ok" => "[OK]",
            "info" => "[BİLGİ]",
            "warn" => "[UYARI]",
            "error" => "[HATA]",
            _ => "[?]",
        };
        let mut lines = vec![
            format!(
                "Abrek Optimizer Doctor v{}  (Kernel: {})",
                self.version, self.kernel
            ),
            format!(
                "Özet: {} tamam, {} bilgi, {} uyarı, {} hata",
                self.ok_count(),
                self.info_count(),
                self.warn_count(),
                self.error_count()
            ),
            String::new(),
        ];
        for c in &self.checks {
            lines.push(format!("{:<8} {}: {}", icon(&c.status), c.title, c.detail));
            if !c.hint.is_empty() {
                lines.push(format!("         → {}", c.hint));
            }
        }
        lines.join("\n")
    }
}

fn push(
    report: &mut DoctorReport,
    id: &str,
    title: &str,
    status: &str,
    detail: impl Into<String>,
    hint: &str,
) {
    report.checks.push(DoctorCheck {
        id: id.to_string(),
        title: title.to_string(),
        status: status.to_string(),
        detail: detail.into(),
        hint: hint.to_string(),
    });
}

// ---------------------------------------------------------------------------
// Denetimler
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
fn check_privileged_helper_with(
    report: &mut DoctorReport,
    helper: Option<&Path>,
    pkexec: Option<&str>,
    legacy: &Path,
    wrapper: Option<&Path>,
) {
    match (helper, pkexec) {
        (Some(h), Some(_)) => push(
            report,
            "privhelper",
            "Ayrıcalıklı yardımcı",
            "ok",
            format!("Kurulu ve güvenilir: {}", h.display()),
            "",
        ),
        (Some(_), None) => push(
            report,
            "privhelper",
            "Ayrıcalıklı yardımcı",
            "error",
            "privhelper kurulu ancak pkexec (polkit) bulunamadı.",
            "polkit paketini kurun (ör. pacman -S polkit).",
        ),
        (None, _) => push(
            report,
            "privhelper",
            "Ayrıcalıklı yardımcı",
            "warn",
            "privhelper kurulu değil; uygulama ayrıcalıklı işlemler için terminale düşer.",
            "Güvenli pkexec tabanlı kullanım için: ./install.sh --system-only",
        ),
    }
    if legacy.exists() {
        push(
            report,
            "legacy_sudoers",
            "Eski NOPASSWD sudoers kuralı",
            "warn",
            format!(
                "{} hâlâ mevcut — şifresiz geniş sudo yetkisi verir.",
                legacy.display()
            ),
            "Kaldırın: sudo rm -f /etc/sudoers.d/90-abrek-optimizer (yeni sürüm gerekmez).",
        );
    } else {
        push(
            report,
            "legacy_sudoers",
            "Eski NOPASSWD sudoers kuralı",
            "ok",
            "Bulunmuyor (güvenli).",
            "",
        );
    }
    if let Some(w) = wrapper {
        push(
            report,
            "cli_wrapper",
            "abrek-optimizer komutu",
            "ok",
            format!("PATH'te: {}", w.display()),
            "",
        );
    } else {
        push(
            report,
            "cli_wrapper",
            "abrek-optimizer komutu",
            "info",
            "PATH'te yok. Oyun sarmalayıcısı (--game) için install.sh gerekli.",
            "Kurmak için: ./install.sh",
        );
    }
}

fn check_privileged_helper(report: &mut DoctorReport) {
    let helper = find_helper();
    let pkexec = pkexec_path();
    let wrapper = which::which("abrek-optimizer").ok();
    check_privileged_helper_with(
        report,
        helper.as_deref(),
        pkexec.as_deref(),
        Path::new(LEGACY_SUDOERS),
        wrapper.as_deref(),
    );
}

fn check_sysctl_conf_path(report: &mut DoctorReport, conf: &Path, bak: &Path) {
    if !conf.exists() {
        push(
            report,
            "sysctl_conf",
            "Abrek sysctl dosyası",
            "info",
            format!("{} yok (kalıcı sysctl ayarı yazılmamış).", conf.display()),
            "",
        );
        return;
    }
    let text = match fs::read_to_string(conf) {
        Ok(t) => t,
        Err(e) => {
            push(
                report,
                "sysctl_conf",
                "Abrek sysctl dosyası",
                "warn",
                format!("Okunamadı: {}", e),
                "",
            );
            return;
        }
    };
    let re = regex::Regex::new(SYSCTL_LINE_PATTERN).expect("geçerli sysctl satır regex'i");
    let bad: Vec<String> = text
        .lines()
        .filter(|ln| !ln.trim().is_empty() && !re.is_match(ln))
        .map(|ln| ln.trim().to_string())
        .collect();
    if let Some(first) = bad.first() {
        let sample: String = first.chars().take(60).collect();
        push(
            report,
            "sysctl_conf",
            "Abrek sysctl dosyası",
            "warn",
            format!("{} geçersiz satır: {:?}", bad.len(), sample),
            "Dosyayı düzeltin veya Abrek Optimizer sysctl ayarlarını geri alın.",
        );
    } else {
        let extra = if bak.exists() { " (yedek mevcut)" } else { "" };
        push(
            report,
            "sysctl_conf",
            "Abrek sysctl dosyası",
            "ok",
            format!("Geçerli{}.", extra),
            "",
        );
    }
}

fn check_sysctl_conf(report: &mut DoctorReport) {
    check_sysctl_conf_path(
        report,
        Path::new(ABREK_SYSCTL_CONF),
        Path::new(ABREK_SYSCTL_BAK),
    );
}

fn check_cpu_power(st: &Status, report: &mut DoctorReport) {
    if !st.cpu_governor.is_empty() {
        if st.cpu_governor == "performance" {
            push(
                report,
                "governor",
                "CPU governor",
                "ok",
                "performance (oyun için ideal).",
                "",
            );
        } else {
            push(
                report,
                "governor",
                "CPU governor",
                "warn",
                format!("Şu an '{}'; performance değil.", st.cpu_governor),
                "Oyun Modu → CPU governor → performance ya da hazır profil uygulayın.",
            );
        }
    } else {
        push(
            report,
            "governor",
            "CPU governor",
            "info",
            "cpufreq bilgisi okunamadı (sanal makine olabilir).",
            "",
        );
    }
    if !st.epp.is_empty() {
        if st.epp == "performance" {
            push(report, "epp", "AMD EPP", "ok", "performance.", "");
        } else {
            push(
                report,
                "epp",
                "AMD EPP",
                "warn",
                format!("Şu an '{}'; performance değil.", st.epp),
                "Oyun Modu → AMD EPP → performance.",
            );
        }
    }
    if !st.power_profile.is_empty() {
        if st.power_profile == "performance" {
            push(report, "ppd", "Güç profili (PPD)", "ok", "performance.", "");
        } else {
            push(
                report,
                "ppd",
                "Güç profili (PPD)",
                "warn",
                format!("Şu an '{}'; performance değil.", st.power_profile),
                "Oyun Modu → Güç profili → performance.",
            );
        }
    }
}

fn check_memory_network(st: &Status, report: &mut DoctorReport) {
    let cc_ok = (st.tcp_cc == "bbr" || st.tcp_cc == "bbr3") && st.tcp_qdisc == "fq";
    let cc = if st.tcp_cc.is_empty() {
        "?"
    } else {
        &st.tcp_cc
    };
    let qd = if st.tcp_qdisc.is_empty() {
        "?"
    } else {
        &st.tcp_qdisc
    };
    push(
        report,
        "bbr",
        "TCP BBR + fq",
        if cc_ok { "ok" } else { "info" },
        format!(
            "{} / {}{}",
            cc,
            qd,
            if cc_ok {
                ""
            } else {
                " — BBR+fq önerilir (düşük gecikme, yüksek throughput)."
            }
        ),
        if cc_ok {
            ""
        } else {
            "Öneriler → TCP BBR + fq qdisc."
        },
    );

    if st.zram_active {
        let sw_ok = st.swappiness >= 100;
        push(
            report,
            "swappiness",
            "Swappiness",
            if sw_ok { "ok" } else { "warn" },
            format!(
                "swappiness={} (zram aktif){}",
                st.swappiness,
                if sw_ok {
                    ""
                } else {
                    "; zram varken 100+ önerilir."
                }
            ),
            if sw_ok {
                ""
            } else {
                "Oyun Modu → Swappiness (zram için 180)."
            },
        );
    } else {
        let sw_ok = st.swappiness <= 30;
        push(
            report,
            "swappiness",
            "Swappiness",
            if sw_ok { "ok" } else { "info" },
            format!("swappiness={} (zram yok)", st.swappiness),
            if sw_ok {
                ""
            } else {
                "SSD/oyun için 10 önerilir."
            },
        );
    }

    let thp_ok = st.thp == "madvise" || st.thp == "never";
    push(
        report,
        "thp",
        "Transparent Hugepage",
        if thp_ok { "ok" } else { "warn" },
        format!(
            "{}{}",
            if st.thp.is_empty() {
                "bilinmiyor"
            } else {
                &st.thp
            },
            if thp_ok {
                ""
            } else {
                " — 'always' gecikme dalgalanması yapabilir."
            }
        ),
        if thp_ok {
            ""
        } else {
            "Oyun Modu → THP → madvise."
        },
    );

    let mm_ok = st.vm_max_map_count >= 1_000_000;
    push(
        report,
        "max_map_count",
        "vm.max_map_count",
        if mm_ok { "ok" } else { "info" },
        format!("{}", st.vm_max_map_count),
        if mm_ok {
            ""
        } else {
            "Proton oyunları için 1048576 önerilir."
        },
    );

    if st.zram_active {
        push(
            report,
            "zram",
            "zram",
            "ok",
            format!("Aktif ({} MiB).", st.zram_size / (1024 * 1024)),
            "",
        );
    } else {
        push(
            report,
            "zram",
            "zram",
            "info",
            "Aktif değil (isteğe bağlı; düşük RAM'de yararlı).",
            "",
        );
    }
}

fn check_scheduler(st: &Status, report: &mut DoctorReport) {
    let base = go::scx_basename(&st.scx_running);
    if base == "bpfland" {
        push(
            report,
            "scx",
            "SCX scheduler",
            "ok",
            format!("scx_bpfland çalışıyor ({}).", st.scx_running),
            "",
        );
    } else if !base.is_empty() {
        push(
            report,
            "scx",
            "SCX scheduler",
            "warn",
            format!("scx_{} çalışıyor; oyunlar için scx_bpfland önerilir.", base),
            "Oyun Modu → SCX scheduler → scx_bpfland (Gaming).",
        );
    } else if st.has_scx_loader || st.scx_loader_service == "active" {
        let svc = if st.scx_loader_service.is_empty() {
            "?"
        } else {
            &st.scx_loader_service
        };
        push(
            report,
            "scx",
            "SCX scheduler",
            "warn",
            format!(
                "scx_loader kurulu/aktif (servis: {}) ama scheduler yüklü değil.",
                svc
            ),
            "scx_loader servisini yeniden başlatın veya Oyun Modu'ndan scx_bpfland seçin.",
        );
    } else {
        push(
            report,
            "scx",
            "SCX scheduler",
            "info",
            "scx_loader kurulu değil (isteğe bağlı; sched-ext çekirdek desteği gerekir).",
            "",
        );
    }

    if st.ananicy_service == "active" && st.has_gamemode {
        push(
            report,
            "ananicy",
            "ananicy-cpp / GameMode çakışması",
            "warn",
            "ananicy-cpp aktif ve GameMode kurulu; süreç öncelikleri çakışabilir.",
            "Oyun Profilleri → 'ananicy-cpp çakışmasını gider' tweak'ini uygulayın.",
        );
    } else if st.ananicy_service == "active" {
        push(
            report,
            "ananicy",
            "ananicy-cpp",
            "info",
            "Aktif (GameMode yok, çakışma beklenmiyor).",
            "",
        );
    }
}

fn check_gpu(st: &Status, report: &mut DoctorReport) {
    if st.gpu_vendor == "AMD" {
        if st.amd_gpu_level == "high" {
            push(
                report,
                "amd_gpu_level",
                "AMD GPU performans seviyesi",
                "ok",
                "high (power_dpm_force_performance_level).",
                "",
            );
        } else if !st.amd_gpu_level.is_empty() {
            push(
                report,
                "amd_gpu_level",
                "AMD GPU performans seviyesi",
                "warn",
                format!(
                    "Şu an '{}'; oyun sırasında clock düşüşü/stutter olabilir.",
                    st.amd_gpu_level
                ),
                "Oyun Modu → AMD GPU → high (oturumluk) veya oyun profili/sarmalayıcı.",
            );
        } else {
            push(
                report,
                "amd_gpu_level",
                "AMD GPU performans seviyesi",
                "info",
                "Seviye okunamadı (kart pasif/askıda veya sysfs erişilemez); müdahale gerekmez.",
                "",
            );
        }
        if !st.amd_x3d_mode.is_empty() {
            push(
                report,
                "amd_x3d",
                "AMD 3D V-Cache",
                "ok",
                format!("Mod: {} ({}).", st.amd_x3d_mode, st.amd_x3d_path),
                "",
            );
        }
    } else if st.gpu_vendor == "NVIDIA" {
        push(
            report,
            "gpu",
            "GPU",
            "info",
            format!(
                "NVIDIA: {}. Oyunlarda PowerMizer maksimum performans önerilir.",
                st.gpu_name
            ),
            "",
        );
    } else if !st.gpu_vendor.is_empty() {
        push(
            report,
            "gpu",
            "GPU",
            "info",
            format!("{} {}", st.gpu_vendor, st.gpu_name),
            "",
        );
    } else {
        push(report, "gpu", "GPU", "info", "GPU tespit edilemedi.", "");
    }
}

fn check_desktop_audio(st: &Status, report: &mut DoctorReport) {
    if st.is_kde() {
        let mut parts: Vec<String> = Vec::new();
        if st.kwin_allow_tearing {
            parts.push("AllowTearing=true".to_string());
        }
        if !st.kwin_latency_policy.is_empty() {
            parts.push(format!("LatencyPolicy={}", st.kwin_latency_policy));
        }
        let kwin_ok = st.kwin_allow_tearing && st.kwin_latency_policy == "ExtremelyLow";
        push(
            report,
            "kwin",
            "KWin gecikme ayarları",
            if kwin_ok { "ok" } else { "info" },
            if parts.is_empty() {
                "AllowTearing/LatencyPolicy ayarlanmamış.".to_string()
            } else {
                parts.join(", ")
            },
            if kwin_ok {
                ""
            } else {
                "KWin şeffaflık/gecikme kartından AllowTearing + ExtremelyLow uygulayın."
            },
        );
    }
    push(
        report,
        "pipewire",
        "PipeWire RT önceliği",
        if st.pipewire_rt { "ok" } else { "info" },
        if st.pipewire_rt {
            "Aktif (SCHED_FIFO/RR)."
        } else {
            "RT önceliği yok (ses çıtırtısı olasılığı)."
        },
        if st.pipewire_rt {
            ""
        } else {
            "Oyun Modu → PipeWire RT önceliği."
        },
    );
}

fn check_tools(st: &Status, report: &mut DoctorReport) {
    let mut missing: Vec<&str> = Vec::new();
    if !st.has_mangohud {
        missing.push("MangoHud");
    }
    if !st.has_gamemode {
        missing.push("GameMode");
    }
    if !st.has_gamescope {
        missing.push("Gamescope");
    }
    if !missing.is_empty() {
        push(
            report,
            "gaming_tools",
            "Oyun araçları",
            "info",
            format!(
                "Kurulu olmayan isteğe bağlı araçlar: {}",
                missing.join(", ")
            ),
            "Oyun Profilleri → Eksik tweak'leri uygula veya Oyun Modu → Oyun araçları.",
        );
    } else {
        push(
            report,
            "gaming_tools",
            "Oyun araçları",
            "ok",
            "MangoHud, GameMode ve Gamescope kurulu.",
            "",
        );
    }
    if st.mitigations_off {
        push(
            report,
            "mitigations",
            "CPU mitigations",
            "info",
            "mitigations=off çekirdek parametresi aktif (daha yüksek performans, daha düşük güvenlik).",
            "",
        );
    }
    if !st.split_lock_detect.is_empty() {
        let status = if st.split_lock_detect == "warn" || st.split_lock_detect == "off" {
            "ok"
        } else {
            "info"
        };
        push(
            report,
            "split_lock",
            "split_lock_detect",
            status,
            &st.split_lock_detect,
            "",
        );
    }
}

/// Tüm denetimleri çalıştırır. `st` verilmezse sistem durumu okunur.
pub fn run_doctor_with(st: Option<&Status>, include_sysctl_file: bool) -> DoctorReport {
    let owned;
    let st = match st {
        Some(s) => s,
        None => {
            owned = go::read_status();
            &owned
        }
    };
    let mut report = DoctorReport {
        kernel: st.kernel.clone(),
        ..Default::default()
    };
    check_privileged_helper(&mut report);
    if include_sysctl_file {
        check_sysctl_conf(&mut report);
    }
    check_cpu_power(st, &mut report);
    check_memory_network(st, &mut report);
    check_scheduler(st, &mut report);
    check_gpu(st, &mut report);
    check_desktop_audio(st, &mut report);
    check_tools(st, &mut report);
    report
}

pub fn run_doctor() -> DoctorReport {
    run_doctor_with(None, true)
}

/// CLI çıkış kodu: hata varsa 1, yoksa 0.
pub fn doctor_exit_code(report: &DoctorReport) -> i32 {
    if report.error_count() > 0 {
        1
    } else {
        0
    }
}

pub fn check_summary_counts(report: &DoctorReport) -> BTreeMap<String, usize> {
    let s = report.summary();
    BTreeMap::from([
        ("ok".to_string(), s.ok),
        ("info".to_string(), s.info),
        ("warn".to_string(), s.warn),
        ("error".to_string(), s.error),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn temp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "abrek-doctor-test-{}-{}-{}",
            label,
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn healthy_status() -> Status {
        Status {
            kernel: "6.12-cachyos".into(),
            cpu_governor: "performance".into(),
            epp: "performance".into(),
            power_profile: "performance".into(),
            tcp_cc: "bbr".into(),
            tcp_qdisc: "fq".into(),
            swappiness: 180,
            zram_active: true,
            zram_size: 8 * 1024 * 1024,
            vm_max_map_count: 1048576,
            thp: "madvise".into(),
            scx_running: "bpfland_1.1.4_x86_64_unknown_linux_gnu".into(),
            has_scx_loader: true,
            scx_loader_service: "active".into(),
            ananicy_service: "inactive".into(),
            has_gamemode: true,
            has_mangohud: true,
            has_gamescope: true,
            pipewire_rt: true,
            gpu_vendor: "AMD".into(),
            gpu_name: "RX 7800 XT".into(),
            amd_gpu_level: "high".into(),
            amd_x3d_mode: "cache".into(),
            amd_x3d_path: "/sys/bus/platform/drivers/amd_x3d_vcache/x/amd_x3d_mode".into(),
            desktop_env: "KDE".into(),
            compositor: "wayland".into(),
            kwin_allow_tearing: true,
            kwin_latency_policy: "ExtremelyLow".into(),
            ..Default::default()
        }
    }

    fn report_with_deps(
        st: &Status,
        helper: bool,
        pkexec: bool,
        legacy: &Path,
        wrapper: bool,
    ) -> DoctorReport {
        let mut report = DoctorReport {
            kernel: st.kernel.clone(),
            ..Default::default()
        };
        let h = PathBuf::from("/usr/local/lib/abrek-optimizer/privhelper.py");
        let w = PathBuf::from("/usr/bin/abrek-optimizer");
        check_privileged_helper_with(
            &mut report,
            if helper { Some(h.as_path()) } else { None },
            if pkexec {
                Some("/usr/bin/pkexec")
            } else {
                None
            },
            legacy,
            if wrapper { Some(w.as_path()) } else { None },
        );
        check_cpu_power(st, &mut report);
        check_memory_network(st, &mut report);
        check_scheduler(st, &mut report);
        check_gpu(st, &mut report);
        check_desktop_audio(st, &mut report);
        check_tools(st, &mut report);
        report
    }

    #[test]
    fn healthy_and_error_exit_codes() {
        let legacy = Path::new("/nonexistent/legacy-sudoers");
        let st = healthy_status();
        let report = report_with_deps(&st, true, true, legacy, true);
        assert!(report.healthy());
        assert_eq!(report.error_count(), 0);
        assert_eq!(doctor_exit_code(&report), 0);
        let get = |id: &str| report.checks.iter().find(|c| c.id == id).unwrap();
        assert_eq!(get("privhelper").status, "ok");
        assert_eq!(get("legacy_sudoers").status, "ok");
        assert_eq!(get("amd_gpu_level").status, "ok");
        assert_eq!(get("amd_x3d").status, "ok");
        assert_eq!(get("scx").status, "ok");
        assert_eq!(get("bbr").status, "ok");
        assert_eq!(get("swappiness").status, "ok");
        let data = report.to_dict();
        assert_eq!(data["summary"]["error"], 0);
        assert_eq!(
            data["checks"].as_array().unwrap().len(),
            report.checks.len()
        );
        let parsed: serde_json::Value = serde_json::from_str(&report.to_json()).unwrap();
        assert_eq!(parsed["healthy"], true);
        assert_eq!(check_summary_counts(&report)["ok"], report.ok_count());
        let text = report.format_text();
        assert!(text.contains("[OK]") && text.contains("Abrek Optimizer Doctor"));

        // Privhelper kurulu ama pkexec yok → hata, çıkış kodu 1
        let bad = report_with_deps(&st, true, false, legacy, true);
        assert_eq!(bad.error_count(), 1);
        assert!(!bad.healthy());
        assert_eq!(doctor_exit_code(&bad), 1);
        assert_eq!(
            bad.checks
                .iter()
                .find(|c| c.id == "privhelper")
                .unwrap()
                .status,
            "error"
        );

        // Yardımcı yok → yalnızca uyarı (çıkış kodu 0)
        let warn = report_with_deps(&st, false, true, legacy, true);
        assert_eq!(warn.error_count(), 0);
        assert!(warn.warn_count() >= 1);
        assert_eq!(doctor_exit_code(&warn), 0);

        // Eski sudoers dosyası varsa uyarı
        let tmp = temp_dir("legacy");
        let legacy_file = tmp.join("legacy-sudoers");
        fs::write(&legacy_file, "x").unwrap();
        let rep = report_with_deps(&st, true, true, &legacy_file, true);
        let leg = rep
            .checks
            .iter()
            .find(|c| c.id == "legacy_sudoers")
            .unwrap();
        assert_eq!(leg.status, "warn");
        assert!(leg.hint.contains("90-abrek-optimizer"));
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn warnings_sysctl_file_and_tools() {
        let tmp = temp_dir("sysctl");
        let conf = tmp.join("99-abrek.conf");
        let bak = tmp.join("99-abrek.bak");
        let st = Status {
            kernel: "6.12".into(),
            cpu_governor: "powersave".into(),
            epp: "balance_power".into(),
            power_profile: "balanced".into(),
            tcp_cc: "cubic".into(),
            tcp_qdisc: "fq_codel".into(),
            swappiness: 60,
            zram_active: true,
            vm_max_map_count: 65530,
            thp: "always".into(),
            scx_running: "rusty_1.0.0_x86_64".into(),
            has_scx_loader: true,
            scx_loader_service: "active".into(),
            ananicy_service: "active".into(),
            has_gamemode: true,
            gpu_vendor: "AMD".into(),
            amd_gpu_level: String::new(),
            mitigations_off: true,
            has_mangohud: false,
            has_gamescope: false,
            ..Default::default()
        };
        let mut report = DoctorReport {
            kernel: st.kernel.clone(),
            ..Default::default()
        };
        check_privileged_helper_with(
            &mut report,
            None,
            None,
            Path::new("/nonexistent/legacy-sudoers"),
            None,
        );
        check_sysctl_conf_path(&mut report, &conf, &bak);
        check_cpu_power(&st, &mut report);
        check_memory_network(&st, &mut report);
        check_scheduler(&st, &mut report);
        check_gpu(&st, &mut report);
        check_desktop_audio(&st, &mut report);
        check_tools(&st, &mut report);
        let by_id = |id: &str| report.checks.iter().find(|c| c.id == id).unwrap().clone();
        assert_eq!(by_id("sysctl_conf").status, "info");
        assert_eq!(by_id("governor").status, "warn");
        assert_eq!(by_id("epp").status, "warn");
        assert_eq!(by_id("ppd").status, "warn");
        assert_eq!(by_id("bbr").status, "info");
        assert_eq!(by_id("swappiness").status, "warn");
        assert_eq!(by_id("thp").status, "warn");
        assert_eq!(by_id("scx").status, "warn");
        assert!(by_id("scx").detail.contains("scx_rusty"));
        assert_eq!(by_id("ananicy").status, "warn");
        assert_eq!(by_id("amd_gpu_level").status, "info");
        assert_eq!(by_id("pipewire").status, "info");
        assert_eq!(by_id("mitigations").status, "info");
        assert_eq!(by_id("gaming_tools").status, "info");
        assert!(by_id("gaming_tools").detail.contains("MangoHud"));

        let mut st2 = st.clone();
        st2.amd_gpu_level = "auto".into();
        let mut report2 = DoctorReport::default();
        check_gpu(&st2, &mut report2);
        assert_eq!(
            report2
                .checks
                .iter()
                .find(|c| c.id == "amd_gpu_level")
                .unwrap()
                .status,
            "warn"
        );

        fs::write(&conf, "# yorum\nvm.swappiness = 180\n").unwrap();
        let mut good = DoctorReport {
            kernel: "k".into(),
            ..Default::default()
        };
        check_sysctl_conf_path(&mut good, &conf, &bak);
        assert_eq!(good.checks[0].status, "ok");

        fs::write(&conf, "vm.swappiness = 180\nbozuk satır\n").unwrap();
        let mut bad = DoctorReport {
            kernel: "k".into(),
            ..Default::default()
        };
        check_sysctl_conf_path(&mut bad, &conf, &bak);
        assert_eq!(bad.checks[0].status, "warn");
        assert!(bad.checks[0].detail.contains("geçersiz"));

        fs::write(&conf, "vm.swappiness = 180\n").unwrap();
        fs::write(&bak, "vm.swappiness = 60\n").unwrap();
        let mut good2 = DoctorReport {
            kernel: "k".into(),
            ..Default::default()
        };
        check_sysctl_conf_path(&mut good2, &conf, &bak);
        assert_eq!(good2.checks[0].status, "ok");
        assert!(good2.checks[0].detail.contains("yedek"));
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn include_sysctl_file_flag_and_scheduler_branches() {
        let st = healthy_status();
        let report = run_doctor_with(Some(&st), false);
        assert!(!report.checks.iter().any(|c| c.id == "sysctl_conf"));

        // scx_loader var ama scheduler yok
        let mut s = healthy_status();
        s.scx_running.clear();
        let mut rep = DoctorReport::default();
        check_scheduler(&s, &mut rep);
        let scx = rep.checks.iter().find(|c| c.id == "scx").unwrap();
        assert_eq!(scx.status, "warn");
        assert!(scx.detail.contains("scx_loader kurulu/aktif"));

        // scx_loader yok
        s.has_scx_loader = false;
        s.scx_loader_service.clear();
        let mut rep = DoctorReport::default();
        check_scheduler(&s, &mut rep);
        assert_eq!(
            rep.checks.iter().find(|c| c.id == "scx").unwrap().status,
            "info"
        );

        // mitigations kapalı + split_lock_detect
        let mut s = healthy_status();
        s.split_lock_detect = "off".into();
        let mut rep = DoctorReport::default();
        check_tools(&s, &mut rep);
        let sl = rep.checks.iter().find(|c| c.id == "split_lock").unwrap();
        assert_eq!(sl.status, "ok");
        s.split_lock_detect = "warn".into();
        s.mitigations_off = true;
        let mut rep = DoctorReport::default();
        check_tools(&s, &mut rep);
        assert!(rep.checks.iter().any(|c| c.id == "mitigations"));

        // NVIDIA / diğer / bilinmeyen GPU
        let nv = Status {
            gpu_vendor: "NVIDIA".into(),
            gpu_name: "RTX 4070".into(),
            ..Default::default()
        };
        let mut rep = DoctorReport::default();
        check_gpu(&nv, &mut rep);
        let g = rep.checks.iter().find(|c| c.id == "gpu").unwrap();
        assert!(g.detail.contains("NVIDIA: RTX 4070"));
        let mut rep = DoctorReport::default();
        check_gpu(&Status::default(), &mut rep);
        assert!(rep.checks[0].detail.contains("tespit edilemedi"));
    }
}
