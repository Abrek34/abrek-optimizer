use super::commands::*;
use super::helpers::{has, ppd_available_profiles, scx_basename};
use super::models::{Recommendation, RecommendationScope, Status};

const SESSION_SUFFIX: &str = " Bu ayar oturumluktur: yeniden başlatmada sıfırlanır.";
const PERSISTENT_SUFFIX: &str =
    " Bu ayar kalıcıdır: yapılandırmaya yazılır ve yeniden başlatmada korunur.";

pub fn recommended_for_competitive_fps(st: &Status) -> Vec<Recommendation> {
    let mut recs: Vec<Recommendation> = Vec::new();

    // 1) Performance profili (PPD)
    let ppd = ppd_available_profiles();
    let has_perf = ppd.iter().any(|p| p == "performance");
    if has_perf
        && !st.power_profile.is_empty()
        && st.power_profile != "performance"
        && has("powerprofilesctl")
    {
        recs.push(Recommendation {
            title: "Güç profilini 'performance' yap".into(),
            rationale: format!(
                "Şu an '{}'. 'performance' profili düşük gecikme ve maksimum frekans sağlar; oyun sırasında CPU'nun güç tasarrufuna girip FPS düşürmesini engeller. Steam'de 'game-performance %command%' kullanırsan otomatik devreye girer. Bu ayar kalıcıdır: PPD seçilen profili kendi durum dosyasında saklar; servis etkin olduğu sürece yeniden başlatmada korunur.",
                st.power_profile
            ),
            commands: vec![cmd_power_profile("performance")],
            severity: "critical".into(),
            scope: RecommendationScope::Persistent,
        });
    } else if has("powerprofilesctl") && !has_perf {
        recs.push(Recommendation {
            title: "Bu makinede 'performance' güç profili yok".into(),
            rationale: "power-profiles-daemon yalnızca 'balanced' ve 'power-saver' sunuyor; firmware/sürücü desteği olmadığı için 'performance' yok. Bu durumda CPU governor'ı 'performance' yapmak işe yarar. Bu bir bilgi notudur: değişiklik yapılmaz ve yeniden başlatmayı etkilemez.".into(),
            commands: vec![],
            severity: "info".into(),
            scope: RecommendationScope::Info,
        });
    }

    // 2) CPU governor
    if !st.cpu_governor.is_empty() && st.cpu_governor != "performance" {
        recs.push(Recommendation {
            title: "CPU governor: performance".into(),
            rationale: format!(
                "Şu an '{}'. 'performance' governor frekansın düşmesini engeller; FPS ve 1% low üzerindeki etkisi donanıma göre değişir ve ölçülmelidir.{}",
                st.cpu_governor, SESSION_SUFFIX
            ),
            commands: vec![cmd_set_governor("performance")],
            severity: "critical".into(),
            scope: RecommendationScope::Session,
        });
    }

    // 3) AMD EPP
    if (st.cpu_driver.contains("amd-pstate")) && !st.epp.is_empty() && st.epp != "performance" {
        recs.push(Recommendation {
            title: "AMD EPP: performance".into(),
            rationale: format!(
                "amd-pstate-epp tercihi şu an '{}'. 'performance' yapınca CPU clock'ları oyun süresince yukarıda kalır; düşük frekansa düşüşten kaynaklanan takılmalar azalır.{}",
                st.epp, SESSION_SUFFIX
            ),
            commands: vec![cmd_set_epp("performance")],
            severity: "critical".into(),
            scope: RecommendationScope::Session,
        });
    }

    // 4) Scheduler önerisi
    let scx_name = scx_basename(&st.scx_running);
    if st.has_scx_loader && scx_name != "bpfland" && scx_name != "lavd" {
        let reason = if !scx_name.is_empty() {
            format!("Şu an 'scx_{}' çalışıyor; oyunlarda daha fazla FPS dalgalanması ve mikro takılmaya yol açabilir. ", scx_name)
        } else if ["inactive", "failed", "missing"].contains(&st.scx_loader_service.as_str()) {
            "scx_loader servisi kapalı olduğu için sched-ext oyun zamanlayıcısı devre dışı; arka plan görevleri CPU'yu oyunla paylaşır, 1% low FPS düşer ve mikro takılmalar artar. ".into()
        } else {
            "scx_loader açık ama çalışan bir scx scheduler yok; sched-ext oyun zamanlayıcısı devre dışı olduğu için oyunlarda CPU zamanlama avantajı kullanılmıyor. ".into()
        };
        recs.push(Recommendation {
            title: "scx_bpfland Gaming scheduler".into(),
            rationale: format!(
                "{}scx_bpfland oyun odaklı bir sched_ext zamanlayıcısıdır; scx_lavd ve varsayılan EEVDF ile farkı bu makinede ölçümle karşılaştırılmalıdır. Bu ayar kalıcıdır: /etc/scx_loader.toml dosyasına yazılır ve scx_loader servisi etkinleştirilir; yeniden başlatmada korunur.",
                reason
            ),
            commands: vec![cmd_scx_set_scheduler("scx_bpfland", "gaming")],
            severity: "warn".into(),
            scope: RecommendationScope::Persistent,
        });
    }

    // 5) BBR + fq
    if (st.tcp_cc != "bbr" && st.tcp_cc != "bbr3") || st.tcp_qdisc != "fq" {
        recs.push(Recommendation {
            title: "TCP BBR + fq qdisc (online oyun gecikmesi)".into(),
            rationale: format!(
                "Şu an '{} / {}'. BBR + fq, kayıp/gecikme koşullarına göre paket zamanlamasını değiştirir; online oyun gecikmesi üzerindeki etkisi ölçülmelidir (garanti ping düşüşü değildir).{}",
                if st.tcp_cc.is_empty() { "bilinmiyor" } else { &st.tcp_cc },
                if st.tcp_qdisc.is_empty() { "bilinmiyor" } else { &st.tcp_qdisc },
                PERSISTENT_SUFFIX
            ),
            commands: vec![cmd_enable_bbr(true)],
            severity: "warn".into(),
            scope: RecommendationScope::Persistent,
        });
    }

    // 6) Swappiness
    if st.zram_active {
        if st.swappiness < 100 {
            recs.push(Recommendation {
                title: "zram için swappiness'i artır (180)".into(),
                rationale: format!(
                    "Şu an {}. zram aktif olduğunda yüksek swappiness RAM baskısında daha hızlı sıkıştırma yapar, oyunlarda daha az takılma olur. CachyOS varsayılanı 180.{}",
                    st.swappiness, PERSISTENT_SUFFIX
                ),
                commands: vec![cmd_set_swappiness(180, true)],
                severity: "info".into(),
                scope: RecommendationScope::Persistent,
            });
        }
    } else if st.swappiness > 30 {
        recs.push(Recommendation {
            title: "Swappiness'i düşür (10)".into(),
            rationale: format!(
                "Şu an {}. zram yok; düşük değer RAM'i swap'a karşı tercih ettirir ve disk-tabanlı swap kullanımını azaltır.{}",
                st.swappiness, PERSISTENT_SUFFIX
            ),
            commands: vec![cmd_set_swappiness(10, true)],
            severity: "warn".into(),
            scope: RecommendationScope::Persistent,
        });
    }

    // 7) max_map_count
    if st.vm_max_map_count > 0 && st.vm_max_map_count < 1048576 {
        recs.push(Recommendation {
            title: "vm.max_map_count = 1048576".into(),
            rationale: format!(
                "Şu an {}. Modern DX12 oyunları (Star Citizen, Hogwarts Legacy, CS2 dahil bazı Proton oyunları) bu değer küçük olunca crash veriyor.{}",
                st.vm_max_map_count, PERSISTENT_SUFFIX
            ),
            commands: vec![cmd_sysctl(&[("vm.max_map_count", "1048576")], true)],
            severity: "critical".into(),
            scope: RecommendationScope::Persistent,
        });
    }

    // 8) AMD 3D V-Cache
    if !st.amd_x3d_mode.is_empty() && st.amd_x3d_mode != "cache" {
        recs.push(Recommendation {
            title: "AMD 3D V-Cache: cache modu".into(),
            rationale: format!(
                "Şu an '{}'. 3D V-Cache'li CCD'nin oyun performansına katkısı iş yüküne ve çözünürlüğe göre değişir; 'cache' modu oyunlar için genellikle önerilir, ancak kazancı bu makinede ölçülmelidir.{}",
                st.amd_x3d_mode, SESSION_SUFFIX
            ),
            commands: vec![cmd_amd_x3d_mode("cache", &st.amd_x3d_path)],
            severity: "critical".into(),
            scope: RecommendationScope::Session,
        });
    }

    // 9) NVIDIA prefer max perf
    if st.gpu_vendor == "NVIDIA" && has("nvidia-settings") {
        recs.push(Recommendation {
            title: "NVIDIA: Prefer Maximum Performance".into(),
            rationale: format!(
                "NVIDIA sürücüsü varsayılan olarak boşta/oyun sırasında GPU gücünü kısabilir; bu ayar PowerMizer'ı maksimum performansta sabitler.{} Kalıcı için autostart girdisi gerekir.",
                SESSION_SUFFIX
            ),
            commands: vec![cmd_nvidia_max_perf()],
            severity: "warn".into(),
            scope: RecommendationScope::Session,
        });
    }

    // 10) AMD GPU perf level
    if st.gpu_vendor == "AMD" && !st.amd_gpu_level.is_empty() && st.amd_gpu_level != "high" {
        recs.push(Recommendation {
            title: "AMD GPU: power_dpm_force_performance_level=high".into(),
            rationale: format!(
                "Şu an '{}' seviyesinde. 'auto' kaldığında oyun sırasında GPU clock'ları düşebilir; bu da düşük FPS ve stutter yapar. 'high' clock'ları yukarıda tutar.{}",
                st.amd_gpu_level, SESSION_SUFFIX
            ),
            commands: vec![cmd_amd_gpu_perf_level("high")],
            severity: "warn".into(),
            scope: RecommendationScope::Session,
        });
    }

    // 11) ananicy-cpp — GameMode varsa çakışmayı önlemek için kapatmayı öner;
    // yoksa ve kapalıysa açmayı öner. İki tweak birbirine zıt öneri üretmemeli.
    if st.has_ananicy_cpp && st.has_gamemode && st.ananicy_service == "active" {
        recs.push(Recommendation {
            title: "ananicy-cpp servisini kapat (GameMode çakışması)".into(),
            rationale: format!(
                "ananicy-cpp ve GameMode birlikte aktifken süreç öncelikleri çakışabilir; ananicy-cpp servisini kapatmak bu çakışmayı önler.{}",
                PERSISTENT_SUFFIX
            ),
            commands: vec![cmd_disable_service("ananicy-cpp.service")],
            severity: "warn".into(),
            scope: RecommendationScope::Persistent,
        });
    } else if st.has_ananicy_cpp && !st.has_gamemode && st.ananicy_service != "active" {
        recs.push(Recommendation {
            title: "ananicy-cpp servisini aç".into(),
            rationale: format!(
                "ananicy-cpp kurulu ve kapalı; oyun süreçlerine öncelik vermesi için açılabilir (GameMode kurulu değil). Etkisi ölçülmelidir.{}",
                PERSISTENT_SUFFIX
            ),
            commands: vec![cmd_enable_service("ananicy-cpp.service", true)],
            severity: "info".into(),
            scope: RecommendationScope::Persistent,
        });
    }

    // 12) KWin AllowTearing
    if st.is_wayland() && st.is_kde() && !st.kwin_allow_tearing {
        let mut cmds = vec![cmd_kwin_allow_tearing(true)];
        if st.kwin_latency_policy != "ExtremelyLow" {
            cmds.push(cmd_kwin_latency_policy("ExtremelyLow"));
        }
        recs.push(Recommendation {
            title: "KWin AllowTearing aç (Wayland + VRR)".into(),
            rationale: "Şu an kapalı. Wayland'de compositor kapatılamadığı için V-Sync benzeri ek gecikme oluşur; AllowTearing + LatencyPolicy=ExtremelyLow bunu azaltır (VRR monitörlerde önemli). Bu ayar kalıcıdır: kwinrc dosyasına yazılır ve yeniden başlatmada korunur.".into(),
            commands: cmds,
            severity: "info".into(),
            scope: RecommendationScope::Persistent,
        });
    }

    // 13) PPD service
    if ["inactive", "failed", "missing"].contains(&st.ppd_service.as_str())
        && has("powerprofilesctl")
    {
        recs.push(Recommendation {
            title: "power-profiles-daemon servisini aç".into(),
            rationale: format!(
                "PPD servisi kapalı olduğu için 'powerprofilesctl set' çalışmaz; 'game-performance' wrapper'ı da etkisiz kalır. Servis açılınca güç profili otomatik değiştirilebilir.{}",
                PERSISTENT_SUFFIX
            ),
            commands: vec![cmd_enable_service("power-profiles-daemon.service", true)],
            severity: "warn".into(),
            scope: RecommendationScope::Persistent,
        });
    }

    // 14) zram
    if !st.zram_active {
        recs.push(Recommendation {
            title: "zram'i etkinleştir".into(),
            rationale: format!(
                "RAM baskısında takas yerine RAM içi sıkıştırma (lz4) kullanır; özellikle 8-16 GB RAM'de oyunlarda takılmayı azaltır.{}",
                PERSISTENT_SUFFIX
            ),
            commands: vec![cmd_setup_zram()],
            severity: "info".into(),
            scope: RecommendationScope::Persistent,
        });
    }

    // 15) THP
    if st.thp == "always" {
        recs.push(Recommendation {
            title: "THP: madvise'e dön (always yerine)".into(),
            rationale: "Şu an 'always'. Kernel her bellek ayırmada hugepage aradığı için oyunlarda gecikme sıçramaları (latency spike) ve stutter oluşabilir; 'madvise' aynı faydayı daha kontrollü verir. Bu ayar oturumluktur: sysfs'e yazılır ve yeniden başlatmada sıfırlanır (çekirdek varsayılanına döner).".into(),
            commands: vec![cmd_set_thp("madvise")],
            severity: "warn".into(),
            scope: RecommendationScope::Session,
        });
    }

    // 16) PipeWire RT — kalıcıdır ve oyunmodu ölçüm kapsamı dışındadır; yalnızca
    // ses çıtırtısı sorunu için bilgilendirme amaçlı önerilir, FPS kazancı iddia etmez.
    if !st.pipewire_rt {
        recs.push(Recommendation {
            title: "PipeWire RT önceliği (kalıcı; ses için)".into(),
            rationale: "PipeWire gerçek zamanlı öncelik almadığı için yoğun oyunlarda ses takılmaları ve çatlamalar olabilir. Bu ayar kalıcıdır: limits.d dosyasına yazılır ve yeniden başlatmada korunur (yeniden oturum açmak gerekebilir). FPS kazancı garanti etmez; oyunmodu ölçüm kapsamı dışındadır.".into(),
            commands: vec![cmd_pipewire_rt()],
            severity: "info".into(),
            scope: RecommendationScope::Persistent,
        });
    }

    // 17) Oyun araçları
    let mut eksik: Vec<String> = Vec::new();
    if !st.has_gamemode {
        eksik.push("gamemode".into());
    }
    if !st.has_mangohud {
        eksik.push("mangohud".into());
    }
    if !st.has_gamescope {
        eksik.push("gamescope".into());
    }
    if !eksik.is_empty() && has("pacman") {
        let mut pkgs = eksik.clone();
        for x in &eksik {
            if x != "gamescope" {
                pkgs.push(format!("lib32-{}", x));
            }
        }
        recs.push(Recommendation {
            title: format!("Oyun araçları kur: {}", eksik.join(", ")),
            rationale: "gamemode CPU/GPU'yu oyun için önceliklendirir, mangohud FPS/donanım overlay'i sağlar, gamescope düşük gecikmeli compositor sunar. Bu ayar kalıcıdır: paketler kurulu kalır ve yeniden başlatmada korunur.".into(),
            commands: vec![install_packages_command(&pkgs)],
            severity: "info".into(),
            scope: RecommendationScope::Persistent,
        });
    }

    recs
}

/// Belirli kapsamdaki önerilerin komutlarını sırayla döndürür.
pub fn commands_for_scope(
    recs: &[Recommendation],
    scope: RecommendationScope,
) -> Vec<crate::core::privops::PrivCommand> {
    recs.iter()
        .filter(|r| r.scope == scope)
        .flat_map(|r| r.commands.iter().cloned())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base_status() -> Status {
        Status {
            cpu_governor: "performance".into(),
            epp: "performance".into(),
            power_profile: "performance".into(),
            gpu_vendor: "Intel".into(),
            tcp_cc: "bbr".into(),
            tcp_qdisc: "fq".into(),
            swappiness: 180,
            zram_active: true,
            vm_max_map_count: 1048576,
            thp: "madvise".into(),
            pipewire_rt: true,
            has_scx_loader: true,
            scx_loader_service: "active".into(),
            has_gamemode: true,
            has_mangohud: true,
            has_gamescope: true,
            ..Default::default()
        }
    }

    #[test]
    fn scx_versioned_running_is_not_warned() {
        for running in ["bpfland_1.1.4_x86_64_unknown_linux_gnu", "scx_lavd"] {
            let st = Status {
                scx_running: running.into(),
                ..base_status()
            };
            let recs = recommended_for_competitive_fps(&st);
            let scx: Vec<_> = recs
                .iter()
                .filter(|r| r.title.to_lowercase().contains("scx"))
                .collect();
            assert!(scx.is_empty(), "{running}: {scx:?}");
        }
    }

    #[test]
    fn scx_missing_explains_reason() {
        let st = Status {
            scx_running: String::new(),
            scx_loader_service: "inactive".into(),
            ..base_status()
        };
        let recs = recommended_for_competitive_fps(&st);
        let scx: Vec<_> = recs
            .iter()
            .filter(|r| r.title == "scx_bpfland Gaming scheduler")
            .collect();
        assert_eq!(scx.len(), 1);
        assert_eq!(scx[0].severity, "warn");
        assert_eq!(scx[0].scope, RecommendationScope::Persistent);
        assert!(
            scx[0].rationale.contains("scx_loader servisi kapalı"),
            "{}",
            scx[0].rationale
        );
        assert!(scx[0].rationale.contains("devre dışı"));
        assert!(scx[0].rationale.contains("yeniden başlatmada korunur"));
        assert_eq!(scx[0].commands[0].ops[0]["op"], "scx_set");
    }

    #[test]
    fn other_scx_warns_with_current_name() {
        let st = Status {
            scx_running: "rusty_1.0.0_x86_64".into(),
            ..base_status()
        };
        let recs = recommended_for_competitive_fps(&st);
        let scx: Vec<_> = recs
            .iter()
            .filter(|r| r.title == "scx_bpfland Gaming scheduler")
            .collect();
        assert_eq!(scx.len(), 1);
        assert!(
            scx[0].rationale.contains("scx_rusty"),
            "{}",
            scx[0].rationale
        );
    }

    #[test]
    fn amd_gpu_warning_explains_cause() {
        let st = Status {
            gpu_vendor: "AMD".into(),
            amd_gpu_level: "auto".into(),
            ..base_status()
        };
        let recs = recommended_for_competitive_fps(&st);
        let amd: Vec<_> = recs
            .iter()
            .filter(|r| r.title.contains("AMD GPU"))
            .collect();
        assert_eq!(amd.len(), 1);
        assert_eq!(amd[0].scope, RecommendationScope::Session);
        assert!(amd[0].rationale.contains("auto"));
        assert!(amd[0].rationale.to_lowercase().contains("oturumluk"));
        assert!(amd[0].rationale.contains("yeniden başlatmada sıfırlanır"));

        let st = Status {
            gpu_vendor: "AMD".into(),
            amd_gpu_level: String::new(),
            ..base_status()
        };
        let recs = recommended_for_competitive_fps(&st);
        assert!(recs.iter().all(|r| !r.title.contains("AMD GPU")));
    }

    #[test]
    fn ananicy_recommendation_matches_gamemode_conflict_rule() {
        // GameMode varken ananicy-cpp kapalıysa "aç" önerisi üretilmemeli.
        let st = Status {
            has_ananicy_cpp: true,
            ananicy_service: "failed".into(),
            has_gamemode: true,
            ..base_status()
        };
        let recs = recommended_for_competitive_fps(&st);
        assert!(recs.iter().all(|r| !r.title.contains("ananicy")));

        // GameMode varken ananicy-cpp aktifse kapatmayı öner (tweak ile aynı yön).
        let st_active = Status {
            has_ananicy_cpp: true,
            ananicy_service: "active".into(),
            has_gamemode: true,
            ..base_status()
        };
        let recs = recommended_for_competitive_fps(&st_active);
        let close: Vec<_> = recs
            .iter()
            .filter(|r| r.title.contains("ananicy") && r.title.contains("kapat"))
            .collect();
        assert_eq!(close.len(), 1);
        assert_eq!(close[0].scope, RecommendationScope::Persistent);
        assert_eq!(close[0].commands[0].ops[0]["action"], "disable");

        // GameMode yoksa ve ananicy-cpp kapalıysa açma önerisi bilgilendirme olarak kalır.
        let st_no_gm = Status {
            has_ananicy_cpp: true,
            ananicy_service: "failed".into(),
            has_gamemode: false,
            ..base_status()
        };
        let recs = recommended_for_competitive_fps(&st_no_gm);
        let enable: Vec<_> = recs
            .iter()
            .filter(|r| r.title.contains("ananicy") && r.title.contains("aç"))
            .collect();
        assert_eq!(enable.len(), 1);
        assert_eq!(enable[0].commands[0].ops[0]["action"], "enable");
    }

    #[test]
    fn non_optimized_status_produces_expected_core_warnings() {
        let st = Status {
            cpu_governor: "powersave".into(),
            tcp_cc: "cubic".into(),
            tcp_qdisc: "fq_codel".into(),
            swappiness: 60,
            zram_active: false,
            vm_max_map_count: 65530,
            thp: "always".into(),
            pipewire_rt: false,
            has_scx_loader: false,
            has_gamemode: false,
            has_mangohud: false,
            has_gamescope: false,
            ..Default::default()
        };
        let recs = recommended_for_competitive_fps(&st);
        let titles: Vec<&str> = recs.iter().map(|r| r.title.as_str()).collect();
        assert!(titles.iter().any(|t| t.contains("CPU governor")));
        assert!(titles.iter().any(|t| t.starts_with("TCP BBR")));
        assert!(titles.iter().any(|t| t.contains("Swappiness")));
        assert!(titles.iter().any(|t| t.contains("max_map_count")));
        assert!(titles.iter().any(|t| t.contains("zram")));
        assert!(titles.iter().any(|t| t.contains("THP")));
        assert!(titles.iter().any(|t| t.contains("PipeWire")));
        assert!(recs
            .iter()
            .all(|r| matches!(r.severity.as_str(), "info" | "warn" | "critical")));
        assert!(recs.iter().all(|r| r.rationale.contains("yeniden başlat")));
    }

    #[test]
    fn every_recommendation_declares_scope_and_reboot_behavior() {
        let statuses = [
            base_status(),
            Status {
                cpu_governor: "powersave".into(),
                epp: "balance_power".into(),
                power_profile: "balanced".into(),
                cpu_driver: "amd-pstate-epp".into(),
                gpu_vendor: "NVIDIA".into(),
                tcp_cc: "cubic".into(),
                tcp_qdisc: "fq_codel".into(),
                swappiness: 60,
                zram_active: false,
                vm_max_map_count: 65530,
                thp: "always".into(),
                pipewire_rt: false,
                has_scx_loader: true,
                scx_loader_service: "inactive".into(),
                has_ananicy_cpp: true,
                ananicy_service: "active".into(),
                has_gamemode: false,
                has_mangohud: false,
                has_gamescope: false,
                ppd_service: "inactive".into(),
                compositor: "wayland".into(),
                desktop_env: "KDE".into(),
                kwin_allow_tearing: false,
                kwin_latency_policy: "Low".into(),
                ..Default::default()
            },
            Status {
                gpu_vendor: "AMD".into(),
                amd_gpu_level: "auto".into(),
                amd_x3d_mode: "frequency".into(),
                amd_x3d_path: "/sys/bus/platform/drivers/amd_x3d_vcache/1/amd_x3d_mode".into(),
                ..base_status()
            },
        ];
        let mut seen = std::collections::BTreeSet::new();
        for st in &statuses {
            for r in recommended_for_competitive_fps(st) {
                // Bilgi notu dışındaki tüm önerilerin komutu olmalı.
                match r.scope {
                    RecommendationScope::Info => assert!(r.commands.is_empty(), "{}", r.title),
                    RecommendationScope::Session | RecommendationScope::Persistent => {
                        assert!(!r.commands.is_empty(), "{}", r.title);
                    }
                }
                assert!(
                    r.rationale.contains("yeniden başlat"),
                    "yeniden başlatma davranışı eksik: {}",
                    r.title
                );
                if r.scope == RecommendationScope::Session {
                    assert!(r.rationale.contains("yeniden başlatmada sıfırlanır"));
                }
                if r.scope == RecommendationScope::Persistent {
                    assert!(r.rationale.contains("yeniden başlatmada korunur"));
                }
                seen.insert((r.title, r.scope));
            }
        }
        // Önemli kapsam ayrımı: oturumluk ve kalıcı öneriler ayrı işaretlenir.
        assert!(seen
            .iter()
            .any(|(t, s)| t.contains("governor") && *s == RecommendationScope::Session));
        assert!(seen
            .iter()
            .any(|(t, s)| t.starts_with("TCP BBR") && *s == RecommendationScope::Persistent));
        assert!(seen
            .iter()
            .any(|(t, s)| t.contains("PipeWire") && *s == RecommendationScope::Persistent));
        assert!(seen
            .iter()
            .any(|(t, s)| t.contains("scx_bpfland") && *s == RecommendationScope::Persistent));
    }

    #[test]
    fn commands_for_scope_only_returns_that_scope() {
        let st = Status {
            cpu_governor: "powersave".into(),
            tcp_cc: "cubic".into(),
            tcp_qdisc: "fq_codel".into(),
            pipewire_rt: false,
            ..base_status()
        };
        let recs = recommended_for_competitive_fps(&st);
        let session = commands_for_scope(&recs, RecommendationScope::Session);
        let persistent = commands_for_scope(&recs, RecommendationScope::Persistent);
        let info = commands_for_scope(&recs, RecommendationScope::Info);
        assert!(info.is_empty());
        assert!(session.iter().all(|c| c
            .ops
            .first()
            .and_then(|o| o.get("op"))
            .and_then(|v| v.as_str())
            != Some("sysctl")));
        assert!(session.iter().any(|c| c
            .ops
            .iter()
            .any(|o| o.get("op").and_then(|v| v.as_str()) == Some("governor"))));
        assert!(persistent.iter().any(|c| c
            .ops
            .iter()
            .any(|o| o.get("op").and_then(|v| v.as_str()) == Some("sysctl"))));
        let total: usize = recs
            .iter()
            .filter(|r| r.scope != RecommendationScope::Info)
            .map(|r| r.commands.len())
            .sum();
        assert_eq!(session.len() + persistent.len(), total);
    }
}
