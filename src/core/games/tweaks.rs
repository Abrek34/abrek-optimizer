//! Oyun bazlı sistem optimizasyonları — durum-farkında tweak kaydı.
//!
//! Her tweak:
//!
//! * `applicable(st)`: bu makinede/sürümde anlamlı mı? (ör. NVIDIA tweak'i yalnızca NVIDIA'da)
//! * `check(st)`: `Some(true)` = zaten uygun, `Some(false)` = uygulanmalı,
//!   `None` = otomatik doğrulanamaz (manuel/oturumluk).
//! * `commands(st)`: uygulanacak komut listesi (mevcut `gameopt` komut üreticileri
//!   yeniden kullanılır; sudo gerektirenler terminalde çalışır).

use std::fs;
use std::path::PathBuf;
use std::sync::OnceLock;

use crate::core::gameopt::{self as go, Status};
use crate::core::privops::PrivCommand;

use super::cache;
use super::models::GameProfile;

pub type CheckFn = fn(&Status) -> Option<bool>;
pub type CommandsFn = fn(&Status) -> Vec<PrivCommand>;
pub type ApplicableFn = fn(&Status) -> bool;

pub const STATE_OK: &str = "ok";
pub const STATE_NEEDED: &str = "needed";
pub const STATE_MANUAL: &str = "manual";
pub const STATE_NA: &str = "na";

#[derive(Clone, Copy)]
pub struct Tweak {
    pub id: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    /// cpu | memory | network | gpu | compositor | audio | tools
    pub category: &'static str,
    /// critical | warn | info
    pub severity: &'static str,
    commands_fn: CommandsFn,
    check_fn: CheckFn,
    applicable_fn: Option<ApplicableFn>,
}

impl std::fmt::Debug for Tweak {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Tweak")
            .field("id", &self.id)
            .field("category", &self.category)
            .field("severity", &self.severity)
            .finish()
    }
}

impl Tweak {
    pub fn applicable(&self, st: &Status) -> bool {
        match self.applicable_fn {
            Some(f) => f(st),
            None => true,
        }
    }

    pub fn check(&self, st: &Status) -> Option<bool> {
        (self.check_fn)(st)
    }

    pub fn commands(&self, st: &Status) -> Vec<PrivCommand> {
        (self.commands_fn)(st)
    }

    pub fn state(&self, st: &Status) -> &'static str {
        if !self.applicable(st) {
            return STATE_NA;
        }
        match self.check(st) {
            Some(true) => STATE_OK,
            Some(false) => STATE_NEEDED,
            None => STATE_MANUAL,
        }
    }
}

// ---------------------------------------------------------------------------
// Yardımcılar
// ---------------------------------------------------------------------------

fn install_cmd(pkgs: &[String]) -> Vec<PrivCommand> {
    vec![go::install_packages_command(pkgs)]
}

fn arch_pkg(name: &str, lib32: bool) -> Vec<String> {
    if lib32 && go::has("pacman") {
        vec![name.to_string(), format!("lib32-{}", name)]
    } else {
        vec![name.to_string()]
    }
}

fn amd_gpu_perf_levels() -> Vec<String> {
    let mut paths: Vec<PathBuf> = Vec::new();
    if let Ok(rd) = fs::read_dir("/sys/class/drm") {
        for entry in rd.flatten() {
            let p = entry
                .path()
                .join("device")
                .join("power_dpm_force_performance_level");
            if p.exists() {
                paths.push(p);
            }
        }
    }
    paths.sort();
    let mut levels = Vec::new();
    for p in paths {
        if let Ok(txt) = fs::read_to_string(&p) {
            levels.push(txt.trim().to_string());
        }
    }
    levels
}

// ---------------------------------------------------------------------------
// Kontrol ve komut fonksiyonları
// ---------------------------------------------------------------------------

fn check_cpu_governor(st: &Status) -> Option<bool> {
    if st.cpu_governor.is_empty() {
        return None;
    }
    Some(st.cpu_governor == "performance")
}

fn check_epp(st: &Status) -> Option<bool> {
    Some(st.epp == "performance")
}

fn check_bbr(st: &Status) -> Option<bool> {
    if st.tcp_cc.is_empty() {
        return None;
    }
    Some((st.tcp_cc == "bbr" || st.tcp_cc == "bbr3") && st.tcp_qdisc == "fq")
}

fn check_swappiness(st: &Status) -> Option<bool> {
    if st.zram_active {
        Some(st.swappiness >= 100)
    } else {
        Some(st.swappiness <= 30)
    }
}

fn cmd_swappiness(st: &Status) -> Vec<PrivCommand> {
    let target = if st.zram_active { 180 } else { 10 };
    vec![go::cmd_set_swappiness(target, true)]
}

fn check_thp(st: &Status) -> Option<bool> {
    if st.thp.is_empty() {
        return None;
    }
    Some(st.thp != "always")
}

fn check_amd_gpu(st: &Status) -> Option<bool> {
    if !st.amd_gpu_level.is_empty() {
        return Some(st.amd_gpu_level == "high");
    }
    let levels = amd_gpu_perf_levels();
    if levels.is_empty() {
        return None;
    }
    Some(levels.iter().all(|l| l == "high"))
}

fn check_shader_env(st: &Status) -> Option<bool> {
    if st.gpu_vendor.is_empty() {
        return None;
    }
    Some(cache::has_shader_cache_env(&st.gpu_vendor))
}

fn cmd_shader_env(st: &Status) -> Vec<PrivCommand> {
    vec![cache::cmd_shader_cache_env(&st.gpu_vendor)]
}

fn cmd_kwin(st: &Status) -> Vec<PrivCommand> {
    let mut cmds = vec![go::cmd_kwin_allow_tearing(true)];
    if st.kwin_latency_policy != "ExtremelyLow" {
        cmds.push(go::cmd_kwin_latency_policy("ExtremelyLow"));
    }
    cmds
}

fn check_kwin(st: &Status) -> Option<bool> {
    Some(
        st.kwin_allow_tearing
            && (st.kwin_latency_policy.is_empty() || st.kwin_latency_policy == "ExtremelyLow"),
    )
}

fn check_ananicy(st: &Status) -> Option<bool> {
    // gamemode + ananicy-cpp birlikte aktifken nice değerleri çakışır
    Some(!(st.has_gamemode && st.ananicy_service == "active"))
}

fn is_pacman(_st: &Status) -> bool {
    go::has("pacman")
}

fn check_none(_st: &Status) -> Option<bool> {
    None
}

fn check_true(st: &Status) -> Option<bool> {
    Some(st.zram_active)
}

fn check_pipewire(st: &Status) -> Option<bool> {
    Some(st.pipewire_rt)
}

fn applicable_cpu_governor(st: &Status) -> bool {
    !st.cpu_governor.is_empty()
}

fn applicable_epp(st: &Status) -> bool {
    st.cpu_driver.contains("amd-pstate") && !st.epp.is_empty()
}

fn applicable_thp(st: &Status) -> bool {
    !st.thp.is_empty()
}

fn applicable_scx(st: &Status) -> bool {
    st.has_scx_loader
}

fn applicable_shader(st: &Status) -> bool {
    !st.gpu_vendor.is_empty()
}

fn applicable_nvidia(st: &Status) -> bool {
    st.gpu_vendor == "NVIDIA"
}

fn applicable_amd(st: &Status) -> bool {
    st.gpu_vendor == "AMD"
}

fn applicable_kwin(st: &Status) -> bool {
    st.is_kde() && st.is_wayland()
}

fn applicable_ananicy(st: &Status) -> bool {
    st.has_ananicy_cpp
}

fn cmd_max_map(_st: &Status) -> Vec<PrivCommand> {
    vec![go::cmd_sysctl(&[("vm.max_map_count", "1048576")], true)]
}

fn command_governor(_st: &Status) -> Vec<PrivCommand> {
    vec![go::cmd_set_governor("performance")]
}

fn command_epp(_st: &Status) -> Vec<PrivCommand> {
    vec![go::cmd_set_epp("performance")]
}

fn command_bbr(_st: &Status) -> Vec<PrivCommand> {
    vec![go::cmd_enable_bbr(true)]
}

fn command_zram(_st: &Status) -> Vec<PrivCommand> {
    vec![go::cmd_setup_zram()]
}

fn command_thp(_st: &Status) -> Vec<PrivCommand> {
    vec![go::cmd_set_thp("madvise")]
}

fn command_scx(_st: &Status) -> Vec<PrivCommand> {
    vec![go::cmd_scx_set_scheduler("scx_bpfland", "gaming")]
}

fn command_gamemode(_st: &Status) -> Vec<PrivCommand> {
    install_cmd(&arch_pkg("gamemode", true))
}

fn command_mangohud(_st: &Status) -> Vec<PrivCommand> {
    install_cmd(&arch_pkg("mangohud", true))
}

fn command_gamescope(_st: &Status) -> Vec<PrivCommand> {
    install_cmd(&["gamescope".to_string()])
}

fn command_nvidia(_st: &Status) -> Vec<PrivCommand> {
    vec![go::cmd_nvidia_max_perf()]
}

fn command_amd_gpu(_st: &Status) -> Vec<PrivCommand> {
    vec![go::cmd_amd_gpu_perf_level("high")]
}

fn command_pipewire(_st: &Status) -> Vec<PrivCommand> {
    vec![go::cmd_pipewire_rt()]
}

fn command_ananicy(_st: &Status) -> Vec<PrivCommand> {
    vec![go::cmd_disable_service("ananicy-cpp.service")]
}

fn command_proton(_st: &Status) -> Vec<PrivCommand> {
    install_cmd(&["proton-cachyos".to_string()])
}

fn command_game_performance(_st: &Status) -> Vec<PrivCommand> {
    install_cmd(&["cachyos-settings".to_string()])
}

// ---------------------------------------------------------------------------
// Kayıt
// ---------------------------------------------------------------------------

fn build_tweaks() -> Vec<Tweak> {
    vec![
        Tweak {
            id: "max_map_count",
            title: "vm.max_map_count = 1048576",
            description: "Modern DX12/Proton oyunları (Hogwarts Legacy, Baldur's Gate 3, Helldivers 2...) çok sayıda bellek eşlemesi kullanır. Düşük değer harita geçişlerinde çökme ve stutter yapar. Kalıcı olarak /etc/sysctl.d/99-abrekoptimizer.conf'a yazılır.",
            category: "memory",
            severity: "critical",
            commands_fn: cmd_max_map,
            check_fn: |st| {
                if st.vm_max_map_count == 0 {
                    None
                } else {
                    Some(st.vm_max_map_count >= 1048576)
                }
            },
            applicable_fn: None,
        },
        Tweak {
            id: "cpu_performance",
            title: "CPU governor: performance",
            description: "Frekansı sabit yüksekte tutar; %1 low FPS değerlerini iyileştirir. Oturumluktur — kalıcılık için game-performance / PPD performance kullanın.",
            category: "cpu",
            severity: "critical",
            commands_fn: command_governor,
            check_fn: check_cpu_governor,
            applicable_fn: Some(applicable_cpu_governor),
        },
        Tweak {
            id: "epp_performance",
            title: "AMD EPP: performance",
            description: "amd-pstate-epp sürücüsünde enerji-performans tercihini performance yapar; CPU saatleri oyun boyunca yukarıda kalır. (Yalnızca AMD amd-pstate sistemler.)",
            category: "cpu",
            severity: "critical",
            commands_fn: command_epp,
            check_fn: check_epp,
            applicable_fn: Some(applicable_epp),
        },
        Tweak {
            id: "bbr",
            title: "TCP BBR + fq qdisc",
            description: "Online oyunlarda paket jitter'ını azaltır; yüksek gecikmeli bağlantılarda daha kararlı paket teslimi sağlar. Kalıcı sysctl olarak yazılır.",
            category: "network",
            severity: "warn",
            commands_fn: command_bbr,
            check_fn: check_bbr,
            applicable_fn: None,
        },
        Tweak {
            id: "zram",
            title: "zram (RAM/2, lz4)",
            description: "RAM baskısında disk takası yerine sıkıştırılmış bellek kullanır; 8-16 GB RAM'li sistemlerde oyunlarda takılmayı azaltır. zram-generator kurar ve etkinleştirir.",
            category: "memory",
            severity: "info",
            commands_fn: command_zram,
            check_fn: check_true,
            applicable_fn: None,
        },
        Tweak {
            id: "swappiness",
            title: "Swappiness (zram'a göre akıllı)",
            description: "zram aktifken 180 (CachyOS varsayılanı: hızlı sıkıştırma), zram yokken 10 (disk swap'ını son çare yapar). Kalıcı sysctl olarak yazılır.",
            category: "memory",
            severity: "info",
            commands_fn: cmd_swappiness,
            check_fn: check_swappiness,
            applicable_fn: None,
        },
        Tweak {
            id: "thp_madvise",
            title: "Transparent Hugepage: madvise",
            description: "'always' modu her bellek ayırmada hugepage arayarak gecikme sıçramaları yaratır; 'madvise' aynı faydayı kontrollü verir.",
            category: "memory",
            severity: "warn",
            commands_fn: command_thp,
            check_fn: check_thp,
            applicable_fn: Some(applicable_thp),
        },
        Tweak {
            id: "scx_bpfland",
            title: "scx_bpfland Gaming scheduler",
            description: "sched-ext tabanlı oyun öncelikli scheduler. Hibrit CPU'larda en stabil seçenek; scx_lavd'da bilinen bellek sızıntısı (#3340) nedeniyle tercih edilmez.",
            category: "cpu",
            severity: "warn",
            commands_fn: command_scx,
            check_fn: |st| Some(go::scx_basename(&st.scx_running) == "bpfland"),
            applicable_fn: Some(applicable_scx),
        },
        Tweak {
            id: "gamemode",
            title: "GameMode kur",
            description: "Oyun çalışırken CPU governor'ı performance yapar, sürece öncelik verir ve I/O önceliğini artırır. Başlatma seçeneklerinde 'gamemoderun' ile çağrılır.",
            category: "tools",
            severity: "info",
            commands_fn: command_gamemode,
            check_fn: |st| Some(st.has_gamemode),
            applicable_fn: None,
        },
        Tweak {
            id: "mangohud",
            title: "MangoHud kur",
            description: "FPS, frametime ve donanım gösterge paneli. Başlatma seçeneklerine 'mangohud' eklenerek veya gamescope içinde '--mangoapp' ile kullanılır.",
            category: "tools",
            severity: "info",
            commands_fn: command_mangohud,
            check_fn: |st| Some(st.has_mangohud),
            applicable_fn: None,
        },
        Tweak {
            id: "gamescope",
            title: "Gamescope kur",
            description: "Düşük gecikmeli mikro-compositor: çözünürlük ölçekleme, FSR, 4:3 stretch ve tam ekran için kullanılır.",
            category: "tools",
            severity: "info",
            commands_fn: command_gamescope,
            check_fn: |st| Some(st.has_gamescope),
            applicable_fn: None,
        },
        Tweak {
            id: "shader_cache_size",
            title: "Shader önbelleği limiti (12 GB)",
            description: "~/.config/environment.d/abrek-gaming.conf dosyasına Mesa için MESA_SHADER_CACHE_MAX_SIZE=12G, NVIDIA için __GL_SHADER_DISK_CACHE_SIZE=12000000000 yazar. Derlenmiş shader'lar daha uzun süre saklanır, stutter azalır. Değişiklik yeniden oturum açınca etkinleşir.",
            category: "gpu",
            severity: "info",
            commands_fn: cmd_shader_env,
            check_fn: check_shader_env,
            applicable_fn: Some(applicable_shader),
        },
        Tweak {
            id: "nvidia_max_perf",
            title: "NVIDIA: Prefer Maximum Performance",
            description: "PowerMizer'ı maksimum performansa sabitler. Oturumluktur (yeniden başlatınca sıfırlanır); kalıcılık için NVIDIA ayarlarından veya autostart'tan çağırın.",
            category: "gpu",
            severity: "info",
            commands_fn: command_nvidia,
            check_fn: check_none,
            applicable_fn: Some(applicable_nvidia),
        },
        Tweak {
            id: "amd_gpu_perf",
            title: "AMD GPU: performance level = high",
            description: "GPU saatlerini oyun süresince yukarıda tutar; düşük güç durumundan kaynaklanan mikro-stutter'ları azaltır. Kartı zorlar, sıcaklığı izleyin.",
            category: "gpu",
            severity: "warn",
            commands_fn: command_amd_gpu,
            check_fn: check_amd_gpu,
            applicable_fn: Some(applicable_amd),
        },
        Tweak {
            id: "kwin_tearing",
            title: "KWin AllowTearing + düşük gecikme politikası",
            description: "Wayland'de compositor kapatılamaz; bunun yerine KWin'de tearing izni verilir ve LatencyPolicy=ExtremelyLow yapılır. VRR monitörlerde oyunlarda gecikmeyi belirgin azaltır. (KDE Plasma + Wayland)",
            category: "compositor",
            severity: "info",
            commands_fn: cmd_kwin,
            check_fn: check_kwin,
            applicable_fn: Some(applicable_kwin),
        },
        Tweak {
            id: "pipewire_rt",
            title: "PipeWire RT önceliği",
            description: "Ses sunucusuna gerçek zamanlı öncelik verir; oyunda ses çıtırtısı ve gecikmelerini azaltır. Yeniden oturum açmanız önerilir.",
            category: "audio",
            severity: "info",
            commands_fn: command_pipewire,
            check_fn: check_pipewire,
            applicable_fn: None,
        },
        Tweak {
            id: "ananicy_conflict",
            title: "ananicy-cpp çakışmasını gider",
            description: "GameMode ile ananicy-cpp birlikte aktifken süreç öncelikleri çakışabilir; oyunlarda öngörülemez nice değerleri oluşur. ananicy-cpp servisini kapatın.",
            category: "cpu",
            severity: "warn",
            commands_fn: command_ananicy,
            check_fn: check_ananicy,
            applicable_fn: Some(applicable_ananicy),
        },
        Tweak {
            id: "proton_cachyos",
            title: "Proton-CachyOS kur",
            description: "CachyOS'un optimizasyonlu Proton sürümü (fsync, NTSync, oyun yamaları). Steam'de .desktop menüsünden seçilebilir hale gelir; Proton oyunlarında tercih edin.",
            category: "tools",
            severity: "info",
            commands_fn: command_proton,
            check_fn: |st| Some(st.has_proton_cachyos),
            applicable_fn: Some(is_pacman),
        },
        Tweak {
            id: "game_performance",
            title: "game-performance wrapper (CachyOS)",
            description: "CachyOS'un game-performance betiği: oyun açılırken PPD performance, governor ve scheduler ayarlarını otomatik uygular. Başlatma seçeneklerinde 'game-performance %command%' şeklinde kullanılır.",
            category: "tools",
            severity: "info",
            commands_fn: command_game_performance,
            check_fn: |st| Some(st.has_game_performance),
            applicable_fn: Some(is_pacman),
        },
    ]
}

fn tweak_list() -> &'static [Tweak] {
    static LIST: OnceLock<Vec<Tweak>> = OnceLock::new();
    LIST.get_or_init(build_tweaks)
}

/// Tüm kayıtlı tweak'ler (profildeki sıra katalogdan gelir).
pub fn all_tweaks() -> &'static [Tweak] {
    tweak_list()
}

pub fn get_tweak(tweak_id: &str) -> Option<&'static Tweak> {
    tweak_list().iter().find(|t| t.id == tweak_id)
}

/// Oyunun tweak listesini profildeki sırayla döndürür (uygulanamayanlar hariç).
pub fn tweaks_for_game(game: &GameProfile, st: Option<&Status>) -> Vec<&'static Tweak> {
    let mut out: Vec<&'static Tweak> = Vec::new();
    for tid in &game.tweak_ids {
        let Some(tw) = get_tweak(tid) else { continue };
        if let Some(status) = st {
            if !tw.applicable(status) {
                continue;
            }
        }
        out.push(tw);
    }
    out
}

/// Uygulanması gereken (`state == needed`) tweak'lerin komutlarını toplar.
///
/// Dönüş: `(komutlar, açıklamalar, ilgili_tweakler)`.
pub fn apply_plan(
    tweaks: &[&'static Tweak],
    st: &Status,
) -> (Vec<PrivCommand>, Vec<String>, Vec<&'static Tweak>) {
    let mut cmds: Vec<PrivCommand> = Vec::new();
    let mut descs: Vec<String> = Vec::new();
    let mut applied: Vec<&'static Tweak> = Vec::new();
    for tw in tweaks {
        if tw.state(st) != STATE_NEEDED {
            continue;
        }
        let tw_cmds = tw.commands(st);
        if tw_cmds.is_empty() {
            continue;
        }
        applied.push(*tw);
        for c in tw_cmds {
            descs.push(tw.title.to_string());
            cmds.push(c);
        }
    }
    (cmds, descs, applied)
}

/// `(uygun, uygulanmalı, manuel)` sayıları — uygulanamayanlar sayılmaz.
pub fn summarize(tweaks: &[&'static Tweak], st: &Status) -> (usize, usize, usize) {
    let (mut ok, mut needed, mut manual) = (0usize, 0usize, 0usize);
    for tw in tweaks {
        match tw.state(st) {
            STATE_OK => ok += 1,
            STATE_NEEDED => needed += 1,
            STATE_MANUAL => manual += 1,
            _ => {}
        }
    }
    (ok, needed, manual)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status() -> Status {
        Status::default()
    }

    #[test]
    fn registry_has_all_expected_tweaks() {
        let ids: Vec<&str> = all_tweaks().iter().map(|t| t.id).collect();
        let expected = [
            "max_map_count",
            "cpu_performance",
            "epp_performance",
            "bbr",
            "zram",
            "swappiness",
            "thp_madvise",
            "scx_bpfland",
            "gamemode",
            "mangohud",
            "gamescope",
            "shader_cache_size",
            "nvidia_max_perf",
            "amd_gpu_perf",
            "kwin_tearing",
            "pipewire_rt",
            "ananicy_conflict",
            "proton_cachyos",
            "game_performance",
        ];
        for id in expected {
            assert!(get_tweak(id).is_some(), "eksik tweak: {}", id);
        }
        assert_eq!(ids.len(), expected.len());
    }

    #[test]
    fn cpu_governor_and_epp_states() {
        let gov = get_tweak("cpu_performance").unwrap();
        let mut st = status();
        st.cpu_governor = "powersave".into();
        assert_eq!(gov.state(&st), STATE_NEEDED);
        st.cpu_governor = "performance".into();
        assert_eq!(gov.state(&st), STATE_OK);
        st.cpu_governor.clear();
        assert_eq!(gov.state(&st), STATE_NA);

        let epp = get_tweak("epp_performance").unwrap();
        let mut amd = status();
        amd.cpu_driver = "amd-pstate-epp".into();
        amd.epp = "balance_power".into();
        assert_eq!(epp.state(&amd), STATE_NEEDED);
        amd.epp = "performance".into();
        assert_eq!(epp.state(&amd), STATE_OK);
        let mut intel = status();
        intel.cpu_driver = "intel_pstate".into();
        intel.epp = "performance".into();
        assert_eq!(epp.state(&intel), STATE_NA);
    }

    #[test]
    fn bbr_states() {
        let bbr = get_tweak("bbr").unwrap();
        let mut st = status();
        st.tcp_cc = "cubic".into();
        st.tcp_qdisc = "fq_codel".into();
        assert_eq!(bbr.state(&st), STATE_NEEDED);
        st.tcp_cc = "bbr".into();
        st.tcp_qdisc = "fq".into();
        assert_eq!(bbr.state(&st), STATE_OK);
        st.tcp_cc = "bbr3".into();
        assert_eq!(bbr.state(&st), STATE_OK);
        st.tcp_qdisc = "fq_codel".into();
        assert_eq!(bbr.state(&st), STATE_NEEDED);
        st.tcp_cc.clear();
        st.tcp_qdisc.clear();
        assert_eq!(bbr.state(&st), STATE_MANUAL);
    }

    #[test]
    fn swappiness_depends_on_zram() {
        let sw = get_tweak("swappiness").unwrap();
        let mut zram = status();
        zram.zram_active = true;
        zram.swappiness = 60;
        assert_eq!(sw.state(&zram), STATE_NEEDED);
        assert_eq!(
            sw.commands(&zram)[0].argv,
            go::cmd_set_swappiness(180, true).argv
        );
        zram.swappiness = 150;
        assert_eq!(sw.state(&zram), STATE_OK);

        let mut disk = status();
        disk.zram_active = false;
        disk.swappiness = 60;
        assert_eq!(sw.state(&disk), STATE_NEEDED);
        assert_eq!(
            sw.commands(&disk)[0].argv,
            go::cmd_set_swappiness(10, true).argv
        );
        disk.swappiness = 10;
        assert_eq!(sw.state(&disk), STATE_OK);
    }

    #[test]
    fn thp_and_vm_max_map_count() {
        let thp = get_tweak("thp_madvise").unwrap();
        let mut st = status();
        st.thp = "always".into();
        assert_eq!(thp.state(&st), STATE_NEEDED);
        st.thp = "madvise".into();
        assert_eq!(thp.state(&st), STATE_OK);
        st.thp.clear();
        assert_eq!(thp.state(&st), STATE_NA);

        let mmc = get_tweak("max_map_count").unwrap();
        let mut st = status();
        st.vm_max_map_count = 65530;
        assert_eq!(mmc.state(&st), STATE_NEEDED);
        st.vm_max_map_count = 1048576;
        assert_eq!(mmc.state(&st), STATE_OK);
        st.vm_max_map_count = 0;
        assert_eq!(mmc.state(&st), STATE_MANUAL);
    }

    #[test]
    fn kwin_tearing_tweak_states_and_commands() {
        let kw = get_tweak("kwin_tearing").unwrap();
        let mut st = status();
        st.desktop_env = "KDE".into();
        st.compositor = "wayland".into();
        assert_eq!(kw.state(&st), STATE_NEEDED);
        assert_eq!(kw.commands(&st).len(), 2);

        let mut st2 = st.clone();
        st2.kwin_allow_tearing = true;
        st2.kwin_latency_policy = "Low".into();
        assert_eq!(kw.state(&st2), STATE_NEEDED);
        let cmds = kw.commands(&st2);
        assert_eq!(cmds[0].argv, go::cmd_kwin_allow_tearing(true).argv);
        assert_eq!(
            cmds[1].argv,
            go::cmd_kwin_latency_policy("ExtremelyLow").argv
        );

        let mut st3 = st2.clone();
        st3.kwin_latency_policy = "ExtremelyLow".into();
        assert_eq!(kw.state(&st3), STATE_OK);

        let mut st4 = status();
        st4.desktop_env = "GNOME".into();
        st4.compositor = "wayland".into();
        assert_eq!(kw.state(&st4), STATE_NA);
        let mut st5 = status();
        st5.desktop_env = "KDE".into();
        st5.compositor = "x11".into();
        assert_eq!(kw.state(&st5), STATE_NA);
    }

    #[test]
    fn ananicy_conflict_and_scx() {
        let an = get_tweak("ananicy_conflict").unwrap();
        let mut st = status();
        st.has_ananicy_cpp = true;
        st.has_gamemode = true;
        st.ananicy_service = "active".into();
        assert_eq!(an.state(&st), STATE_NEEDED);
        st.ananicy_service = "inactive".into();
        assert_eq!(an.state(&st), STATE_OK);
        let mut st2 = status();
        st2.has_ananicy_cpp = false;
        assert_eq!(an.state(&st2), STATE_NA);

        let scx = get_tweak("scx_bpfland").unwrap();
        let mut s = status();
        s.has_scx_loader = false;
        assert_eq!(scx.state(&s), STATE_NA);
        s.has_scx_loader = true;
        s.scx_running = "scx_lavd".into();
        assert_eq!(scx.state(&s), STATE_NEEDED);
        s.scx_running = "scx_bpfland".into();
        assert_eq!(scx.state(&s), STATE_OK);
        s.scx_running = "bpfland_1.1.4_x86_64_unknown_linux_gnu".into();
        assert_eq!(scx.state(&s), STATE_OK);
        s.scx_running = "rusty_1.0.0_x86_64".into();
        assert_eq!(scx.state(&s), STATE_NEEDED);
    }

    #[test]
    fn shader_cache_env_tweak() {
        let _lock = crate::core::paths::TEST_ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let tmp = std::env::temp_dir().join(format!(
            "abrek-tweak-test-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        let _guard = crate::core::paths::EnvGuard::set(&[(
            "XDG_CONFIG_HOME",
            tmp.to_string_lossy().to_string(),
        )]);
        let tw = get_tweak("shader_cache_size").unwrap();
        let mut st = status();
        st.gpu_vendor = "AMD".into();
        assert_eq!(tw.state(&st), STATE_NEEDED);
        assert!(!cache::has_shader_cache_env("AMD"));

        let env_dir = tmp.join("environment.d");
        fs::create_dir_all(&env_dir).unwrap();
        fs::write(
            env_dir.join("abrek-gaming.conf"),
            "MESA_SHADER_CACHE_MAX_SIZE=12G\n",
        )
        .unwrap();
        assert_eq!(tw.state(&st), STATE_OK);
        st.gpu_vendor = "NVIDIA".into();
        assert_eq!(tw.state(&st), STATE_NEEDED);
        st.gpu_vendor.clear();
        assert_eq!(tw.state(&st), STATE_NA);
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn manual_tweaks_are_reported_as_manual() {
        let mut st = status();
        st.gpu_vendor = "NVIDIA".into();
        st.desktop_env = "KDE".into();
        st.compositor = "x11".into();
        assert_eq!(
            get_tweak("nvidia_max_perf").unwrap().state(&st),
            STATE_MANUAL
        );
        assert_eq!(get_tweak("amd_gpu_perf").unwrap().state(&st), STATE_NA);
    }

    #[test]
    fn tweaks_for_game_filters_inapplicable() {
        let hw = super::super::library::by_id("hogwarts-legacy").unwrap();
        let mut intel = status();
        intel.cpu_driver = "intel_pstate".into();
        intel.epp = "performance".into();
        intel.gpu_vendor = "Intel".into();
        let ids: Vec<&str> = tweaks_for_game(hw, Some(&intel))
            .iter()
            .map(|t| t.id)
            .collect();
        assert!(!ids.contains(&"epp_performance"));
        assert!(!ids.contains(&"nvidia_max_perf"));
        assert!(ids.contains(&"max_map_count"));
        let all_ids: Vec<&str> = tweaks_for_game(hw, None).iter().map(|t| t.id).collect();
        assert!(all_ids.contains(&"epp_performance"));
    }

    #[test]
    fn summarize_and_apply_plan_only_include_needed() {
        let mut st = status();
        st.cpu_governor = "powersave".into();
        st.tcp_cc = "bbr".into();
        st.tcp_qdisc = "fq".into();
        st.vm_max_map_count = 1048576;
        st.swappiness = 10;
        st.zram_active = false;
        let selected = vec![
            get_tweak("cpu_performance").unwrap(),
            get_tweak("bbr").unwrap(),
            get_tweak("swappiness").unwrap(),
        ];
        assert_eq!(summarize(&selected, &st), (2, 1, 0));
        let (cmds, descs, applied) = apply_plan(&selected, &st);
        assert_eq!(
            applied.iter().map(|t| t.id).collect::<Vec<_>>(),
            vec!["cpu_performance"]
        );
        assert_eq!(cmds.len(), 1);
        assert_eq!(descs.len(), 1);
        assert_eq!(cmds[0].argv, go::cmd_set_governor("performance").argv);
    }
}
