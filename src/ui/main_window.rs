use eframe::egui;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc;

use crate::core::pkgmanager::Package;
use crate::core::privops::PrivCommand;
use crate::core::{
    autostart, cleaner, doctor, fpslog, gameopt, games, history, perfmon, pkgmanager, profiles,
    services, snapshot, trend, update,
};
use crate::i18n;
use crate::oyunmodu;
use crate::ui::bg::BackgroundJob;
use crate::ui::bg_ops::{self, PlanOutcome};
use crate::ui::oyunmodu_panels::OyunmoduPanels;
use crate::ui::theme;

type UpdateCheckResult = Result<(Option<update::UpdateInfo>, update::UpdateInfo), String>;

/// Ana penceredeki arka plan işlerinin ana iş parçacığına döndürdüğü sonuç.
#[derive(Default)]
struct BgOutcome {
    status: Option<String>,
    pkg_status: Option<String>,
    pkg_dep_info: Option<String>,
    clean_status: Option<String>,
    /// `(işlem, detay, başarılı)` geçmiş kayıtları.
    history: Vec<(String, String, bool)>,
    refresh_packages: bool,
    clear_pkg_selected: bool,
    refresh_snapshots: bool,
    refresh_sizes: Option<Vec<u64>>,
    service_statuses: Option<Vec<services::ServiceStatus>>,
    refresh_game_status: bool,
}

/// Snapshot'lı plan sonucunu durum mesajı, başarı ve geçmiş detayına çevirir.
fn plan_outcome_parts(out: PlanOutcome) -> (String, bool, String) {
    match out {
        PlanOutcome::Ok { done, .. } => (
            i18n::tr("Tüm adımlar başarıyla tamamlandı."),
            true,
            format!("{done} {}", i18n::tr("adım")),
        ),
        PlanOutcome::Failed {
            error, rollback, ..
        } => {
            let status = match rollback {
                Some(rb) if rb.ok => format!("✗ {}: {}", i18n::tr("Geri alındı"), error),
                Some(rb) => format!(
                    "✗ {}: {} ({})",
                    i18n::tr("Geri alma başarısız"),
                    error,
                    rb.err
                ),
                None => format!("✗ {}", error),
            };
            (status, false, error)
        }
        PlanOutcome::SnapshotFailed { error } => (format!("✗ {}", error), false, error),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Overview,
    Packages,
    Cleanup,
    Startup,
    Performance,
    GameMode,
    Games,
    History,
    Report,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum GameSubTab {
    Recommendations,
    CpuPower,
    MemoryNetwork,
    GpuDesktop,
    ToolsServices,
    ProfilesSnapshots,
    Discovery,
    Benchmark,
    Monitor,
    Sessions,
    Isolation,
    Irq,
}

pub fn run() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1200.0, 720.0])
            .with_min_inner_size([1000.0, 640.0])
            .with_title(i18n::tr("Abrek Optimizer — Sistem ve Oyun Performansı")),
        ..Default::default()
    };
    eframe::run_native(
        "abrek-optimizer",
        options,
        Box::new(|cc| {
            theme::apply(&cc.egui_ctx);
            Box::new(App::new())
        }),
    )
}

struct App {
    tab: Tab,
    game_subtab: GameSubTab,
    status_msg: String,
    show_about: bool,
    show_search: bool,
    search_q: String,

    // overview
    last_snapshot: perfmon::Snapshot,
    health_score: i32,
    recs_overview: Vec<gameopt::Recommendation>,
    trend_samples: Vec<trend::Sample>,

    // packages
    pkgmgr: Option<pkgmanager::PackageManager>,
    packages: Vec<Package>,
    pkg_filter: String,
    pkg_selected: BTreeMap<String, bool>,
    pkg_status: String,
    pkg_purge: bool,
    pkg_cascade: bool,
    pkg_dep_info: String,

    // cleanup
    targets: Vec<cleaner::CleanTarget>,
    target_checked: Vec<bool>,
    target_sizes: Vec<u64>,
    clean_status: String,

    // startup
    xdg_entries: Vec<autostart::AutostartEntry>,
    systemd_entries: Vec<autostart::AutostartEntry>,
    show_systemd: bool,

    // performance
    perf: perfmon::Snapshot,
    procs: Vec<perfmon::ProcInfo>,
    proc_filter: String,

    // game mode
    game_status: Option<gameopt::Status>,
    recs: Vec<gameopt::Recommendation>,
    game_status_text: String,

    // profiles
    profile_name: String,
    profiles: BTreeMap<String, profiles::Profile>,
    selected_profile: String,
    // snapshots
    snapshots: Vec<snapshot::Snapshot>,
    snapshot_name: String,
    selected_snapshot: String,
    snapshot_categories: BTreeMap<String, bool>,
    snapshot_preview: String,
    snapshot_diff: String,

    // games: Steam kütüphanesi + küratörlü katalog
    game_list: Vec<games::GameEntry>,
    games_query: String,
    games_mode_filter: String,
    games_tier_filter: String,
    games_selected_id: String,
    game_launch_cfg: games::LaunchConfig,
    game_env_key: String,
    game_env_val: String,
    game_gamescope_args_text: String,
    game_args_text: String,
    game_custom_launch: String,
    game_validate_msg: String,
    game_shader_size: u64,

    // history
    history_entries: Vec<history::Entry>,

    // report/doctor
    doctor_report: Option<doctor::Report>,
    update_msg: String,
    update_enabled: bool,
    update_cached: Option<update::UpdateInfo>,
    update_rx: Option<mpsc::Receiver<UpdateCheckResult>>,
    /// Kök gerektiren işlemler ve uzun süren sorgular için tek arka plan yuvası.
    bg: BackgroundJob<BgOutcome>,

    // fps logs
    fps_logs: Vec<PathBuf>,
    fps_scanned: bool,
    fps_before_path: Option<PathBuf>,
    fps_after_path: Option<PathBuf>,
    fps_before: Option<fpslog::FpsStats>,
    fps_after: Option<fpslog::FpsStats>,
    fps_msg: String,
    fps_comparison_text: String,

    // services
    service_statuses: Vec<services::ServiceStatus>,
    service_checked: Vec<bool>,

    // oyunmodu 0. aşama keşif raporu (salt okunur)
    discovery_report: Option<oyunmodu::discover::DiscoveryReport>,
    discovery_json: bool,
    // oyunmodu 1., 2., 4., 5. ve 6. aşama panelleri
    oyunmodu_panels: OyunmoduPanels,
}

impl App {
    fn new() -> Self {
        let pkgmgr = pkgmanager::PackageManager::detect().ok();
        let targets = cleaner::default_targets();
        let n = targets.len();
        let first_game = games::all_games().first();
        let selected_id = first_game.map(|g| g.id.clone()).unwrap_or_default();
        let launch_cfg = first_game.map(|g| g.launch.clone()).unwrap_or_default();
        let shader_size = first_game.map(games::cache::shader_cache_size).unwrap_or(0);
        let mut categories = BTreeMap::new();
        for cat in snapshot::RESTORE_CATEGORIES {
            categories.insert(cat.to_string(), true);
        }
        let update_enabled = update::update_check_enabled();
        let update_cached = update::cached_update_info();
        let service_statuses = services::get_statuses();
        let sc = service_statuses.len();
        let mut app = Self {
            tab: Tab::Overview,
            game_subtab: GameSubTab::Recommendations,
            status_msg: String::new(),
            show_about: false,
            show_search: false,
            search_q: String::new(),
            last_snapshot: perfmon::snapshot(),
            health_score: 0,
            recs_overview: Vec::new(),
            trend_samples: trend::samples(60),
            pkgmgr,
            packages: Vec::new(),
            pkg_filter: String::new(),
            pkg_selected: BTreeMap::new(),
            pkg_status: String::new(),
            pkg_purge: true,
            pkg_cascade: false,
            pkg_dep_info: String::new(),
            targets,
            target_checked: vec![false; n],
            target_sizes: vec![0; n],
            clean_status: String::new(),
            xdg_entries: autostart::list_xdg_autostart(None),
            systemd_entries: Vec::new(),
            show_systemd: false,
            perf: perfmon::snapshot(),
            procs: perfmon::top_processes("memory", 25),
            proc_filter: String::new(),
            game_status: None,
            recs: Vec::new(),
            game_status_text: String::new(),
            profile_name: String::new(),
            profiles: profiles::load_all(),
            selected_profile: String::new(),
            snapshots: snapshot::list_snapshots(),
            snapshot_name: String::new(),
            selected_snapshot: String::new(),
            snapshot_categories: categories,
            snapshot_preview: String::new(),
            snapshot_diff: String::new(),
            game_list: games::scan_installed_games(),
            games_query: String::new(),
            games_mode_filter: "all".to_string(),
            games_tier_filter: "all".to_string(),
            games_selected_id: selected_id,
            game_launch_cfg: launch_cfg,
            game_env_key: String::new(),
            game_env_val: String::new(),
            game_gamescope_args_text: "-f".to_string(),
            game_args_text: String::new(),
            game_custom_launch: String::new(),
            game_validate_msg: String::new(),
            game_shader_size: shader_size,
            history_entries: history::entries(200),
            doctor_report: None,
            update_msg: String::new(),
            update_enabled,
            update_cached,
            update_rx: None,
            bg: BackgroundJob::new(),
            fps_logs: Vec::new(),
            fps_scanned: false,
            fps_before_path: None,
            fps_after_path: None,
            fps_before: None,
            fps_after: None,
            fps_msg: String::new(),
            fps_comparison_text: String::new(),
            service_statuses,
            service_checked: vec![false; sc],
            discovery_report: None,
            discovery_json: false,
            oyunmodu_panels: OyunmoduPanels::new(),
        };
        app.refresh_health();
        app.refresh_game_status();
        if let Err(e) = oyunmodu::supervisor::spawn_watchdog_for_current_process() {
            log::warn!("{e}");
        }
        if update::should_auto_check(None) {
            app.start_update_check();
        }
        app
    }

    fn refresh_health(&mut self) {
        let s = perfmon::snapshot();
        let mut score = 100i32;
        if s.disk_percent > 90.0 {
            score -= 20;
        } else if s.disk_percent > 80.0 {
            score -= 10;
        }
        if s.swap_percent > 50.0 {
            score -= 10;
        }
        if s.mem_percent > 90.0 {
            score -= 10;
        }
        self.health_score = score.clamp(0, 100);
        self.last_snapshot = s.clone();
        let _ = trend::record_sample(self.health_score, s.disk_used, s.mem_used);
        self.trend_samples = trend::samples(60);
        let st = gameopt::read_status();
        self.recs_overview = gameopt::recommended_for_competitive_fps(&st);
    }

    fn refresh_packages(&mut self) {
        if let Some(pm) = &self.pkgmgr {
            self.packages = pm.list_installed();
            self.pkg_status = i18n::tr_with(
                "{manager}: {count} paket",
                &[
                    ("manager", pm.name()),
                    ("count", &self.packages.len().to_string()),
                ],
            );
        }
    }

    fn refresh_startup(&mut self) {
        self.xdg_entries = autostart::list_xdg_autostart(None);
        if self.show_systemd {
            self.systemd_entries = autostart::list_systemd_user_units();
        }
    }

    fn refresh_perf(&mut self) {
        self.perf = perfmon::snapshot();
        self.procs = perfmon::top_processes("memory", 30);
    }

    fn refresh_game_status(&mut self) {
        gameopt::clear_status_cache(true);
        let st = gameopt::read_status();
        self.recs = gameopt::recommended_for_competitive_fps(&st);
        self.game_status_text = format!(
            "Kernel: {} | {}: {} | EPP: {} | THP: {} | Swappiness: {} | TCP: {}/{} | GPU: {} {}",
            st.kernel,
            i18n::tr("Governor"),
            st.cpu_governor,
            st.epp,
            st.thp,
            st.swappiness,
            st.tcp_cc,
            st.tcp_qdisc,
            st.gpu_vendor,
            st.gpu_name
        );
        self.game_status = Some(st);
    }

    fn refresh_games(&mut self) {
        self.game_list = games::scan_installed_games();
    }

    fn refresh_history(&mut self) {
        self.history_entries = history::entries(300);
    }

    fn refresh_snapshots(&mut self) {
        self.snapshots = snapshot::list_snapshots();
    }

    fn select_game(&mut self, id: &str) {
        self.games_selected_id = id.to_string();
        if let Some(g) = games::by_id(id) {
            self.game_launch_cfg = g.launch.clone();
            self.game_gamescope_args_text = g.launch.gamescope_args.join(" ");
            self.game_args_text = g.launch.game_args.join(" ");
            self.game_shader_size = games::cache::shader_cache_size(g);
            self.game_validate_msg.clear();
        }
    }

    fn is_steam_installed(&self, appid: i64) -> bool {
        self.game_list.iter().any(|g| g.appid == appid)
    }

    fn selected_packages(&self) -> Vec<String> {
        self.pkg_selected
            .iter()
            .filter(|(_, v)| **v)
            .map(|(k, _)| k.clone())
            .collect()
    }

    fn bg_busy_notice(&mut self) {
        self.status_msg = i18n::tr("Arka plan işlemi sürüyor; tamamlanmasını bekleyin.");
    }

    fn start_bg<F>(&mut self, label: &str, status: &str, job: F)
    where
        F: FnOnce() -> BgOutcome + Send + 'static,
    {
        if self.bg.is_busy() {
            self.bg_busy_notice();
            return;
        }
        self.status_msg = status.to_string();
        if let Err(e) = self.bg.start(label.to_string(), job) {
            self.status_msg = format!("✗ {}", e);
        }
    }

    fn apply_bg_outcome(&mut self, out: BgOutcome) {
        if let Some(s) = out.status {
            self.status_msg = s;
        }
        if let Some(s) = out.pkg_status {
            self.pkg_status = s;
        }
        if let Some(s) = out.pkg_dep_info {
            self.pkg_dep_info = s;
        }
        if let Some(s) = out.clean_status {
            self.clean_status = s;
        }
        for (action, detail, ok) in out.history {
            history::record(&action, &detail, ok);
        }
        if out.refresh_game_status {
            gameopt::clear_status_cache(true);
            self.refresh_game_status();
        }
        if out.refresh_packages {
            self.refresh_packages();
        }
        if out.clear_pkg_selected {
            self.pkg_selected.clear();
        }
        if let Some(sizes) = out.refresh_sizes {
            if sizes.len() == self.targets.len() {
                self.target_sizes = sizes;
            }
        }
        if let Some(statuses) = out.service_statuses {
            self.service_statuses = statuses;
            self.service_checked
                .resize(self.service_statuses.len(), false);
        }
        if out.refresh_snapshots {
            self.refresh_snapshots();
        }
    }

    fn poll_bg(&mut self) {
        let Some(result) = self.bg.poll() else {
            return;
        };
        match result {
            Ok((_label, out)) => self.apply_bg_outcome(out),
            Err(label) => {
                self.status_msg = format!(
                    "✗ {}: {}",
                    i18n::tr("Arka plan işi beklenmedik şekilde sona erdi"),
                    label
                );
            }
        }
    }

    /// Sistem ayarı komutunu snapshot zorunlu planla uygular; snapshot
    /// alınamazsa komut çalışmaz, başarısızlıkta snapshot geri yüklenir.
    fn apply_system_command(&mut self, cmd: PrivCommand, action: &str, detail: &str) {
        if self.bg.is_busy() {
            self.bg_busy_notice();
            return;
        }
        let action = action.to_string();
        let detail = detail.to_string();
        let label = i18n::tr("Sistem ayarı uygulanıyor...");
        self.start_bg(&label, &label, move || {
            let out = bg_ops::run_system_plan_job(i18n::tr("Sistem ayarı"), vec![cmd]);
            let (status, ok, error) = plan_outcome_parts(out);
            BgOutcome {
                status: Some(status),
                history: vec![(action, if ok { detail } else { error }, ok)],
                refresh_game_status: true,
                refresh_snapshots: true,
                ..Default::default()
            }
        });
    }

    /// Sistem ayarı `ops` listesini snapshot zorunlu planla uygular.
    fn apply_ops(&mut self, ops: &[serde_json::Value], action: &str, detail: &str) {
        if ops.is_empty() {
            self.status_msg = i18n::tr("Uygulanacak komut yok.");
            return;
        }
        let cmd = PrivCommand::new(Vec::new(), ops.to_vec());
        self.apply_system_command(cmd, action, detail);
    }

    /// Snapshot'sız kullanıcı komutunu (argv) veya ham `ops` listesini yürütür.
    fn apply_raw_command(&mut self, cmd: PrivCommand, action: &str, detail: &str) {
        if cmd.argv.is_empty() && cmd.ops.is_empty() {
            self.status_msg = i18n::tr("Uygulanacak komut yok.");
            return;
        }
        if self.bg.is_busy() {
            self.bg_busy_notice();
            return;
        }
        let action = action.to_string();
        let detail = detail.to_string();
        let label = i18n::tr("İşlem uygulanıyor...");
        self.start_bg(&label, &label, move || {
            let res = if cmd.ops.is_empty() {
                bg_ops::run_user_argv(&cmd.argv)
            } else {
                bg_ops::run_priv_ops(&cmd.ops, 1800, true)
            };
            let ok = res.is_ok();
            let status = if ok {
                format!("✓ {}", i18n::tr("İşlem tamamlandı"))
            } else {
                format!(
                    "✗ {}",
                    res.err().unwrap_or_else(|| i18n::tr("bilinmeyen hata"))
                )
            };
            BgOutcome {
                status: Some(status),
                history: vec![(action, detail, ok)],
                refresh_game_status: true,
                ..Default::default()
            }
        });
    }

    /// Snapshot'sız ham `ops` yürütür (paket kurulumu gibi kullanıcı işlemleri).
    fn apply_raw_ops(&mut self, ops: &[serde_json::Value], action: &str, detail: &str) {
        if ops.is_empty() {
            self.status_msg = i18n::tr("Uygulanacak komut yok.");
            return;
        }
        let cmd = PrivCommand::new(Vec::new(), ops.to_vec());
        self.apply_raw_command(cmd, action, detail);
    }

    fn apply_power_profile(&mut self, profile: &str) {
        let cmd = gameopt::cmd_power_profile(profile);
        self.apply_system_command(cmd, "Power profile", profile);
    }

    fn apply_services(&mut self, enable: bool) {
        if self.bg.is_busy() {
            self.bg_busy_notice();
            return;
        }
        let mut commands: Vec<(String, PrivCommand)> = Vec::new();
        for i in 0..self.service_statuses.len() {
            if self.service_checked.get(i).copied().unwrap_or(false)
                && self.service_statuses[i].available
            {
                let def = &self.service_statuses[i].def;
                let cmd = if enable {
                    services::enable_command(def)
                } else {
                    services::disable_command(def)
                };
                commands.push((def.id.clone(), cmd));
            }
        }
        if commands.is_empty() {
            self.status_msg = i18n::tr("Seçili servis yok.");
            return;
        }
        let action = if enable { "Servis aç" } else { "Servis kapat" };
        let label = if enable {
            i18n::tr("Servisler açılıyor...")
        } else {
            i18n::tr("Servisler kapatılıyor...")
        };
        self.start_bg(&label, &label, move || {
            let out = bg_ops::run_services_job(commands);
            let mut history = Vec::new();
            for id in &out.ok {
                history.push((action.to_string(), id.clone(), true));
            }
            for (id, e) in &out.failed {
                history.push((action.to_string(), format!("{id}: {e}"), false));
            }
            let status = if out.failed.is_empty() {
                format!("✓ {}: {}", i18n::tr("Servisler güncellendi"), out.ok.len())
            } else {
                format!(
                    "✗ {}: {} / {}",
                    i18n::tr("Bazı servisler güncellenemedi"),
                    out.failed.len(),
                    out.ok.len() + out.failed.len()
                )
            };
            BgOutcome {
                status: Some(status),
                history,
                service_statuses: Some(services::get_statuses()),
                refresh_game_status: true,
                ..Default::default()
            }
        });
    }

    fn remove_packages_async(&mut self, to_remove: Vec<String>, ops: Vec<serde_json::Value>) {
        if self.bg.is_busy() {
            self.bg_busy_notice();
            return;
        }
        if ops.is_empty() {
            self.pkg_status = i18n::tr("İşlem başlatılamadı.");
            return;
        }
        let count = to_remove.len();
        let names = to_remove.join(", ");
        let label = i18n::tr("Paketler kaldırılıyor...");
        self.start_bg(&label, &label, move || {
            let r = bg_ops::run_priv_ops(&ops, 1800, true);
            let ok = r.is_ok();
            let status = if ok {
                format!("✓ {} {}", count, i18n::tr("paket kaldırıldı"))
            } else {
                format!(
                    "✗ {}",
                    r.err().unwrap_or_else(|| i18n::tr("işlem başarısız"))
                )
            };
            BgOutcome {
                pkg_status: Some(status),
                history: vec![("Paket kaldırma".into(), names, ok)],
                refresh_packages: true,
                clear_pkg_selected: ok,
                ..Default::default()
            }
        });
    }

    fn query_why_depends_async(&mut self, argv: Vec<String>) {
        if self.bg.is_busy() {
            self.bg_busy_notice();
            return;
        }
        let label = i18n::tr("Bağımlılıklar sorgulanıyor...");
        self.start_bg(&label, &label, move || {
            let info = match bg_ops::run_user_output(&argv) {
                Ok(s) => s,
                Err(e) => e,
            };
            BgOutcome {
                pkg_dep_info: Some(info),
                ..Default::default()
            }
        });
    }

    fn autoremove_async(&mut self, ops: Vec<serde_json::Value>) {
        if self.bg.is_busy() {
            self.bg_busy_notice();
            return;
        }
        if ops.is_empty() {
            self.pkg_status = i18n::tr("Kaldırılacak yetim paket yok.");
            return;
        }
        let label = i18n::tr("Yetim paketler kaldırılıyor...");
        self.start_bg(&label, &label, move || {
            let r = bg_ops::run_priv_ops(&ops, 1800, true);
            let ok = r.is_ok();
            let status = if ok {
                format!("✓ {}", i18n::tr("Yetim paketler temizlendi"))
            } else {
                format!(
                    "✗ {}",
                    r.err().unwrap_or_else(|| i18n::tr("işlem başarısız"))
                )
            };
            BgOutcome {
                pkg_status: Some(status),
                history: vec![("Yetim paketler".into(), "autoremove".into(), ok)],
                refresh_packages: true,
                ..Default::default()
            }
        });
    }

    fn clean_pkg_cache_async(&mut self, ops: Vec<serde_json::Value>) {
        if self.bg.is_busy() {
            self.bg_busy_notice();
            return;
        }
        let label = i18n::tr("Paket önbelleği temizleniyor...");
        self.start_bg(&label, &label, move || {
            let r = bg_ops::run_priv_ops(&ops, 1800, true);
            let ok = r.is_ok();
            let status = if ok {
                format!("✓ {}", i18n::tr("Önbellek temizlendi"))
            } else {
                format!(
                    "✗ {}",
                    r.err().unwrap_or_else(|| i18n::tr("işlem başarısız"))
                )
            };
            BgOutcome {
                pkg_status: Some(status),
                history: vec![("Paket önbelleği".into(), "clean".into(), ok)],
                ..Default::default()
            }
        });
    }

    fn cleanup_selected_async(&mut self) {
        if self.bg.is_busy() {
            self.bg_busy_notice();
            return;
        }
        let all_targets = self.targets.clone();
        let selected: Vec<cleaner::CleanTarget> = self
            .targets
            .iter()
            .enumerate()
            .filter(|(i, _)| self.target_checked.get(*i).copied().unwrap_or(false))
            .map(|(_, t)| t.clone())
            .collect();
        let label = i18n::tr("Temizlik yapılıyor...");
        self.start_bg(&label, &label, move || {
            let out = bg_ops::run_cleanup_job(selected);
            let sizes: Vec<u64> = all_targets.iter().map(|t| t.size()).collect();
            let status = format!(
                "{}: {} ({})",
                i18n::tr("Temizlik tamamlandı"),
                cleaner::human_size(out.freed),
                out.cleaned
            );
            BgOutcome {
                clean_status: Some(status),
                history: vec![(
                    "Temizlik".into(),
                    i18n::tr_with(
                        "{n} hedef, {size} boşaltıldı",
                        &[
                            ("n", &out.cleaned.to_string()),
                            ("size", &cleaner::human_size(out.freed)),
                        ],
                    ),
                    out.errors.is_empty(),
                )],
                refresh_sizes: Some(sizes),
                ..Default::default()
            }
        });
    }

    fn apply_recommendations_async(
        &mut self,
        commands: Vec<PrivCommand>,
        action: &str,
        subject: &str,
    ) {
        if self.bg.is_busy() {
            self.bg_busy_notice();
            return;
        }
        if commands.is_empty() {
            self.status_msg = i18n::tr("Uygulanacak öneri yok.");
            return;
        }
        let action = action.to_string();
        let subject = subject.to_string();
        let label = i18n::tr("Öneriler uygulanıyor...");
        self.start_bg(&label, &label, move || {
            let out = bg_ops::run_recommendations_job(commands);
            let (status, ok, outcome_detail) = plan_outcome_parts(out);
            let detail = if ok && !subject.is_empty() {
                format!("{subject} · {outcome_detail}")
            } else {
                outcome_detail
            };
            BgOutcome {
                status: Some(status),
                history: vec![(action, detail, ok)],
                refresh_game_status: true,
                refresh_snapshots: true,
                ..Default::default()
            }
        });
    }

    // -----------------------------------------------------------------------
    // Snapshot yardımcıları
    // -----------------------------------------------------------------------

    fn undo_last_operation(&mut self) {
        if self.bg.is_busy() {
            self.bg_busy_notice();
            return;
        }
        let Some(op) = snapshot::get_last_operation() else {
            self.status_msg = i18n::tr("Geri alınacak işlem yok.");
            return;
        };
        let Some(snap) = snapshot::load(&op.snapshot) else {
            self.status_msg = i18n::tr("Son işlemin snapshot'ı bulunamadı.");
            return;
        };
        let steps = snapshot::restore_steps(&snap, None);
        let snap_name = snap.name.clone();
        let desc = op.description.clone();
        let label = i18n::tr("Geri alınıyor...");
        self.start_bg(&label, &label, move || {
            let r = bg_ops::run_restore_steps(&steps, 600);
            let ok = r.ok;
            let status = if ok {
                let _ = snapshot::delete_snapshot(&snap_name);
                snapshot::clear_last_operation();
                format!(
                    "✓ {} ({} {})",
                    i18n::tr("Son işlem geri alındı"),
                    r.done,
                    i18n::tr("adım")
                )
            } else {
                format!("✗ {}: {}", i18n::tr("Geri alma tamamlanamadı"), r.err)
            };
            BgOutcome {
                status: Some(status),
                history: vec![("Son işlemi geri al".into(), desc, ok)],
                refresh_snapshots: true,
                refresh_game_status: true,
                ..Default::default()
            }
        });
    }

    fn restore_selected_snapshot(&mut self, full: bool) {
        if self.bg.is_busy() {
            self.bg_busy_notice();
            return;
        }
        let name = self.selected_snapshot.clone();
        let snap = match snapshot::load_snapshot(&name) {
            Ok(s) => s,
            Err(e) => {
                self.status_msg = format!("✗ {}", e);
                return;
            }
        };
        let cats_all = snapshot::RESTORE_CATEGORIES
            .iter()
            .all(|c| self.snapshot_categories.get(*c).copied().unwrap_or(true));
        let selected_cats: Vec<&str> = snapshot::RESTORE_CATEGORIES
            .iter()
            .copied()
            .filter(|c| self.snapshot_categories.get(*c).copied().unwrap_or(true))
            .collect();
        let include = if full || cats_all {
            None
        } else {
            Some(selected_cats.as_slice())
        };
        let steps = snapshot::restore_steps(&snap, include);
        let label = i18n::tr("Geri yükleniyor...");
        let hist_name = name.clone();
        self.start_bg(&label, &label, move || {
            let r = bg_ops::run_restore_steps(&steps, 600);
            let ok = r.ok;
            let status = if ok {
                format!(
                    "✓ {}: {} ({} {})",
                    i18n::tr("Snapshot geri yüklendi"),
                    name,
                    r.done,
                    i18n::tr("adım")
                )
            } else {
                format!("✗ {}: {}", i18n::tr("Geri yükleme hatası"), r.err)
            };
            BgOutcome {
                status: Some(status),
                history: vec![("Snapshot restore".into(), hist_name, ok)],
                refresh_game_status: true,
                ..Default::default()
            }
        });
    }

    fn apply_profile(&mut self, name: &str) {
        let Some(p) = self.profiles.get(name).cloned() else {
            return;
        };
        if self.bg.is_busy() {
            self.bg_busy_notice();
            return;
        }
        let steps = p.commands_labeled();
        let profile = name.to_string();
        let hist_profile = profile.clone();
        let label = i18n::tr("Profil uygulanıyor...");
        self.start_bg(&label, &label, move || {
            let out = bg_ops::run_profile_job(
                i18n::tr_with("Profil: {name}", &[("name", &profile)]),
                steps,
            );
            let (status, ok) = match out {
                PlanOutcome::Ok { .. } => (
                    format!("✓ {}: {}", i18n::tr("Profil uygulandı"), profile),
                    true,
                ),
                PlanOutcome::Failed { error, .. } => (
                    format!("✗ {}: {}", i18n::tr("Profil uygulanamadı"), error),
                    false,
                ),
                PlanOutcome::SnapshotFailed { error } => (format!("✗ {}", error), false),
            };
            BgOutcome {
                status: Some(status),
                history: vec![("Profil".into(), hist_profile, ok)],
                refresh_game_status: true,
                refresh_snapshots: true,
                ..Default::default()
            }
        });
    }

    fn apply_game_tweaks(&mut self, game: games::GameProfile) {
        let Some(st) = self.game_status.clone() else {
            self.status_msg = i18n::tr("Sistem durumu henüz okunmadı.");
            return;
        };
        if self.bg.is_busy() {
            self.bg_busy_notice();
            return;
        }
        let tweaks = games::tweaks_for_game(&game, Some(&st));
        let (cmds, _descs, _applied) = games::apply_plan(&tweaks, &st);
        if cmds.is_empty() {
            self.status_msg = format!("{}: {}", game.name, i18n::tr("uygulanacak tweak yok."));
            return;
        }
        let game_name = game.name.clone();
        let job_name = game.name.clone();
        let label = i18n::tr("Oyun tweak'leri uygulanıyor...");
        self.start_bg(&label, &label, move || {
            let out = bg_ops::run_game_tweaks_job(job_name.clone(), cmds);
            let (status, ok) = match out {
                PlanOutcome::Ok { .. } => (
                    format!("✓ {}: {}", job_name, i18n::tr("tweak'ler uygulandı")),
                    true,
                ),
                PlanOutcome::Failed {
                    error, rollback, ..
                } => {
                    let status = match rollback {
                        Some(rb) if rb.ok => format!(
                            "✗ {}: {}",
                            i18n::tr("Tweak uygulanamadı, geri alındı"),
                            error
                        ),
                        Some(rb) => {
                            format!("✗ {}: {} ({})", i18n::tr("Tweak hatası"), error, rb.err)
                        }
                        None => format!("✗ {}: {}", i18n::tr("Tweak hatası"), error),
                    };
                    (status, false)
                }
                PlanOutcome::SnapshotFailed { error } => (format!("✗ {}", error), false),
            };
            BgOutcome {
                status: Some(status),
                history: vec![("Oyun tweak'leri".into(), game_name, ok)],
                refresh_game_status: true,
                refresh_snapshots: true,
                ..Default::default()
            }
        });
    }

    // -----------------------------------------------------------------------
    // Güncelleme denetimi (arka plan iş parçacığı)
    // -----------------------------------------------------------------------

    fn start_update_check(&mut self) {
        if self.update_rx.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.update_rx = Some(rx);
        self.update_msg = i18n::tr("Güncelleme denetleniyor...").to_string();
        let current = env!("CARGO_PKG_VERSION").to_string();
        std::thread::spawn(move || {
            let res = update::check_for_update(&current, 6.0, true).map_err(|e| e.to_string());
            let _ = tx.send(res);
        });
    }

    fn poll_update(&mut self) {
        let Some(rx) = &self.update_rx else { return };
        let received = match rx.try_recv() {
            Ok(v) => Some(v),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => {
                Some(Err(i18n::tr("güncelleme iş parçacığı kapandı")))
            }
        };
        let Some(result) = received else { return };
        self.update_rx = None;
        self.update_cached = update::cached_update_info();
        self.update_msg = match result {
            Ok((Some(newer), _)) => format!("{}: {}", i18n::tr("Yeni sürüm mevcut"), newer.tag),
            Ok((None, latest)) => format!("{} ({})", i18n::tr("Güncelleme yok"), latest.tag),
            Err(e) => format!("{}: {}", i18n::tr("Güncelleme denetlenemedi"), e),
        };
    }

    // -----------------------------------------------------------------------
    // FPS logları
    // -----------------------------------------------------------------------

    fn scan_fps_logs(&mut self) {
        self.fps_logs = fpslog::find_logs();
        self.fps_scanned = true;
        self.fps_msg = i18n::tr_with(
            "{n} MangoHud logu bulundu.",
            &[("n", &self.fps_logs.len().to_string())],
        );
    }

    fn load_fps_log(&mut self, path: &Path, as_after: bool) {
        match fpslog::parse_file(path) {
            Ok(st) => {
                if as_after {
                    self.fps_after_path = Some(path.to_path_buf());
                    self.fps_after = Some(st);
                } else {
                    self.fps_before_path = Some(path.to_path_buf());
                    self.fps_before = Some(st);
                }
                self.fps_msg = format!("✓ {}", path.display());
            }
            Err(e) => {
                self.fps_msg = format!("✗ {}: {}", path.display(), e);
            }
        }
    }
}

fn autostart_desktop_path() -> PathBuf {
    let base = std::env::var("XDG_CONFIG_HOME")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .or_else(dirs::config_dir)
        .unwrap_or_else(|| PathBuf::from(".config"));
    base.join("autostart").join("abrek-optimizer.desktop")
}

fn app_autostart_enabled() -> bool {
    let path = autostart_desktop_path();
    let Ok(text) = std::fs::read_to_string(&path) else {
        return false;
    };
    let hidden = text
        .lines()
        .any(|l| l.trim().eq_ignore_ascii_case("Hidden=true"));
    let disabled = text.lines().any(|l| {
        l.trim()
            .eq_ignore_ascii_case("X-GNOME-Autostart-enabled=false")
    });
    !hidden && !disabled
}

fn set_app_autostart(enabled: bool) -> Result<(), String> {
    let path = autostart_desktop_path();
    if !enabled {
        if path.exists() {
            std::fs::remove_file(&path).map_err(|e| e.to_string())?;
        }
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let exe = std::env::current_exe()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|_| "abrek-optimizer".to_string());
    let content = format!(
        "[Desktop Entry]\nType=Application\nName=Abrek Optimizer\nComment=Sistem ve oyun performansı\nExec={}\nIcon=abrek-optimizer\nTerminal=false\nX-GNOME-Autostart-enabled=true\n",
        exe
    );
    std::fs::write(&path, content).map_err(|e| e.to_string())
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_update();
        self.poll_bg();
        self.oyunmodu_panels.poll(&mut self.status_msg);
        if ctx.input(|i| i.viewport().close_requested()) {
            let panels_busy = self.oyunmodu_panels.blocks_close();
            if panels_busy || self.bg.is_busy() {
                // Root işlemi veya sarmalanmış komut sürerken kapatmayı ertele:
                // önce çalışan işlem durdurulur ve geri alma tamamlanır.
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                if panels_busy {
                    self.oyunmodu_panels
                        .request_stop_for_close(&mut self.status_msg);
                } else {
                    self.status_msg = i18n::tr(
                        "Arka plan işlemi sürüyor; kapatmadan önce tamamlanmasını bekleyin.",
                    );
                }
            }
        }

        if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::K)) {
            self.show_search = !self.show_search;
        }

        egui::SidePanel::left("nav")
            .resizable(false)
            .exact_width(214.0)
            .frame(
                egui::Frame::none()
                    .fill(theme::PANEL)
                    .inner_margin(egui::Margin::symmetric(12.0, 14.0)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    theme::logo(ui);
                    ui.vertical(|ui| {
                        ui.label(
                            egui::RichText::new("Abrek Optimizer")
                                .size(17.0)
                                .strong()
                                .color(theme::TEXT),
                        );
                        theme::muted(ui, &format!("v{} · Rust/egui", env!("CARGO_PKG_VERSION")));
                    });
                });
                ui.add_space(16.0);
                ui.label(
                    egui::RichText::new(i18n::tr("MENÜ"))
                        .size(11.0)
                        .strong()
                        .color(theme::MUTED),
                );
                ui.add_space(4.0);
                let nav = [
                    (Tab::Overview, "Özet"),
                    (Tab::Packages, "Paketler / Kaldırma"),
                    (Tab::Cleanup, "Temizleme"),
                    (Tab::Startup, "Başlangıç"),
                    (Tab::Performance, "Performans"),
                    (Tab::GameMode, "Oyun Modu"),
                    (Tab::Games, "Oyunlar"),
                    (Tab::History, "Geçmiş"),
                    (Tab::Report, "Rapor"),
                ];
                for (t, label) in nav {
                    if theme::nav_button(ui, &i18n::tr(label), self.tab == t).clicked() {
                        self.activate_tab(t);
                    }
                    ui.add_space(2.0);
                }
                ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                    if ui
                        .add_sized(
                            [ui.available_width(), 34.0],
                            egui::Button::new(i18n::tr("Hakkında")),
                        )
                        .clicked()
                    {
                        self.show_about = true;
                    }
                    if theme::nav_button(ui, &format!("{}  (Ctrl+K)", i18n::tr("Hızlı Ara")), false)
                        .clicked()
                    {
                        self.show_search = !self.show_search;
                    }
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        theme::muted(ui, &format!("{}:", i18n::tr("Dil")));
                        egui::ComboBox::from_id_source("lang")
                            .selected_text(if i18n::current() == "tr" {
                                "Türkçe"
                            } else {
                                "English"
                            })
                            .show_ui(ui, |ui| {
                                if ui
                                    .selectable_label(i18n::current() == "tr", "Türkçe")
                                    .clicked()
                                {
                                    i18n::save("tr");
                                }
                                if ui
                                    .selectable_label(i18n::current() == "en", "English")
                                    .clicked()
                                {
                                    i18n::save("en");
                                }
                            });
                    });
                    ui.separator();
                    theme::muted(ui, &i18n::tr("Ölç, kanıtla, geri al."));
                });
            });

        egui::TopBottomPanel::bottom("bottom")
            .frame(
                egui::Frame::none()
                    .fill(theme::PANEL)
                    .inner_margin(egui::Margin::symmetric(16.0, 8.0)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if self.status_msg.is_empty() {
                        theme::muted(ui, &i18n::tr("Hazır"));
                    } else {
                        ui.label(
                            egui::RichText::new(&self.status_msg)
                                .size(13.0)
                                .color(theme::TEXT),
                        );
                    }
                    if let Some(label) = self.bg.label() {
                        ui.add_space(8.0);
                        ui.spinner();
                        let secs = self.bg.elapsed().map(|d| d.as_secs()).unwrap_or(0);
                        theme::muted(ui, &format!("{} ({secs} sn)", label));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let s = &self.last_snapshot;
                        theme::pill(
                            ui,
                            &format!("Disk {:.0}%", s.disk_percent),
                            theme::INFO,
                            theme::INPUT,
                        );
                        theme::pill(
                            ui,
                            &format!("RAM {:.0}%", s.mem_percent),
                            theme::SUCCESS,
                            theme::INPUT,
                        );
                        theme::pill(
                            ui,
                            &format!("CPU {:.0}%", s.cpu_percent),
                            theme::WARNING,
                            theme::INPUT,
                        );
                    });
                });
            });

        egui::CentralPanel::default()
            .frame(
                egui::Frame::none()
                    .fill(theme::BG)
                    .inner_margin(egui::Margin::symmetric(22.0, 16.0)),
            )
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| match self.tab {
                        Tab::Overview => self.ui_overview(ui),
                        Tab::Packages => self.ui_packages(ui),
                        Tab::Cleanup => self.ui_cleanup(ui),
                        Tab::Startup => self.ui_startup(ui),
                        Tab::Performance => self.ui_performance(ui),
                        Tab::GameMode => self.ui_gamemode(ui),
                        Tab::Games => self.ui_games(ui),
                        Tab::History => self.ui_history(ui),
                        Tab::Report => self.ui_report(ui),
                    });
            });

        if self.show_about {
            egui::Window::new(i18n::tr("Hakkında"))
                .collapsible(false)
                .resizable(false)
                .show(ctx, |ui| {
                    ui.label(egui::RichText::new("Abrek Optimizer").size(18.0).strong());
                    ui.label(format!("v{}", env!("CARGO_PKG_VERSION")));
                    ui.add_space(6.0);
                    ui.label(i18n::tr(
                        "Abrek Optimizer / CachyOS bakım ve oyun performansı aracı.",
                    ));
                    ui.label(i18n::tr(
                        "Rust/egui port — orijinal Python/PySide6 projesinden taşınmıştır.",
                    ));
                    ui.add_space(8.0);
                    if ui.button(i18n::tr("Tamam")).clicked() {
                        self.show_about = false;
                    }
                });
        }

        if self.show_search {
            egui::Window::new(i18n::tr("Hızlı Ara"))
                .collapsible(false)
                .default_width(520.0)
                .show(ctx, |ui| {
                    ui.label(i18n::tr("Sekme, oyun veya komut ara... (yazmaya başlayın)"));
                    ui.text_edit_singleline(&mut self.search_q);
                    let q = games::fold(self.search_q.trim());
                    ui.separator();
                    let mut go: Option<Tab> = None;
                    let items: Vec<(Tab, &str)> = vec![
                        (Tab::Overview, "Özet"),
                        (Tab::Packages, "Paketler / Kaldırma"),
                        (Tab::Cleanup, "Temizleme"),
                        (Tab::Startup, "Başlangıç"),
                        (Tab::Performance, "Performans"),
                        (Tab::GameMode, "Oyun Modu"),
                        (Tab::Games, "Oyunlar"),
                        (Tab::History, "Geçmiş"),
                        (Tab::Report, "Rapor / Doctor"),
                    ];
                    for (t, label) in &items {
                        let l = i18n::tr(label);
                        if (q.is_empty()
                            || games::fold(&l).contains(&q)
                            || games::fold(label).contains(&q))
                            && ui.selectable_label(self.tab == *t, l).clicked()
                        {
                            go = Some(*t);
                        }
                    }
                    let cmds = [
                        "Durumu yenile",
                        "Doctor denetimi",
                        "Güncellemeleri denetle",
                        "Paket listesini yenile",
                        "Temizlik taraması",
                    ];
                    for c in cmds {
                        let l = i18n::tr(c);
                        if (q.is_empty()
                            || games::fold(&l).contains(&q)
                            || games::fold(c).contains(&q))
                            && ui
                                .button(format!("{}: {}", i18n::tr("Komutlar"), l))
                                .clicked()
                        {
                            match c {
                                "Durumu yenile" => {
                                    self.refresh_health();
                                    self.refresh_game_status();
                                    self.status_msg = i18n::tr("Durumu yenile");
                                }
                                "Doctor denetimi" => {
                                    self.doctor_report = Some(doctor::run_doctor());
                                    self.tab = Tab::Report;
                                }
                                "Güncellemeleri denetle" => {
                                    self.tab = Tab::Report;
                                    self.start_update_check();
                                }
                                "Paket listesini yenile" => {
                                    self.tab = Tab::Packages;
                                    self.refresh_packages();
                                }
                                "Temizlik taraması" => {
                                    self.tab = Tab::Cleanup;
                                    self.scan_cleanup();
                                }
                                _ => {}
                            }
                            self.show_search = false;
                        }
                    }
                    if !q.is_empty() {
                        for g in games::search(&self.search_q) {
                            if ui
                                .button(format!(
                                    "{}: {} ({})",
                                    i18n::tr("Oyunlar"),
                                    g.name,
                                    g.steam_appid
                                ))
                                .clicked()
                            {
                                self.tab = Tab::Games;
                                self.select_game(&g.id);
                                self.show_search = false;
                            }
                        }
                    }
                    if let Some(t) = go {
                        self.tab = t;
                        self.show_search = false;
                    }
                    if ui.button(i18n::tr("Kapat")).clicked()
                        || ctx.input(|i| i.key_pressed(egui::Key::Escape))
                    {
                        self.show_search = false;
                    }
                });
        }

        self.oyunmodu_panels
            .show_file_dialog(ctx, &mut self.status_msg);

        if self.tab == Tab::Performance || self.tab == Tab::Overview {
            ctx.request_repaint_after(std::time::Duration::from_secs(2));
            if self.tab == Tab::Performance {
                self.perf = perfmon::snapshot();
            }
            if self.tab == Tab::Overview {
                self.last_snapshot = perfmon::snapshot();
            }
        }
        if self.update_rx.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
        if self.oyunmodu_panels.is_busy() || self.bg.is_busy() {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
    }
}

impl App {
    fn activate_tab(&mut self, t: Tab) {
        self.tab = t;
        match t {
            Tab::Overview => self.refresh_health(),
            Tab::Packages => {
                if self.packages.is_empty() {
                    self.refresh_packages();
                }
            }
            Tab::Startup => self.refresh_startup(),
            Tab::Performance => self.refresh_perf(),
            Tab::GameMode => self.refresh_game_status(),
            Tab::Games => {
                if self.game_list.is_empty() {
                    self.refresh_games();
                }
            }
            Tab::History => self.refresh_history(),
            Tab::Report => self.refresh_health(),
            Tab::Cleanup => {}
        }
    }

    fn scan_cleanup(&mut self) {
        for (i, t) in self.targets.iter().enumerate() {
            self.target_sizes[i] = t.size();
        }
        let total: u64 = self.target_sizes.iter().sum();
        self.clean_status = format!(
            "{}: {}",
            i18n::tr("Tarama tamamlandı"),
            cleaner::human_size(total)
        );
    }

    fn ui_overview(&mut self, ui: &mut egui::Ui) {
        theme::heading(ui, &i18n::tr("Sistem Durumu"));
        let s = self.last_snapshot.clone();
        ui.add_space(6.0);
        let health_color = theme::score_color(self.health_score);
        let health_sub = if self.health_score >= 80 {
            i18n::tr("İyi durum")
        } else if self.health_score >= 50 {
            i18n::tr("Dikkat")
        } else {
            i18n::tr("Kritik")
        };
        ui.horizontal_wrapped(|ui| {
            theme::stat_card(
                ui,
                &i18n::tr("Sağlık skoru"),
                &format!("{}/100", self.health_score),
                &health_sub,
                health_color,
            );
            theme::stat_card(
                ui,
                "CPU",
                &format!("{:.0}%", s.cpu_percent),
                &format!("{:.0} MHz · {:.0}°C", s.cpu_freq_mhz, s.cpu_temp_c),
                theme::INFO,
            );
            theme::stat_card(
                ui,
                "RAM",
                &format!("{:.0}%", s.mem_percent),
                &format!(
                    "{} / {} · Swap {:.0}%",
                    cleaner::human_size(s.mem_used),
                    cleaner::human_size(s.mem_total),
                    s.swap_percent
                ),
                theme::SUCCESS,
            );
            theme::stat_card(
                ui,
                "Disk /",
                &format!("{:.0}%", s.disk_percent),
                &format!(
                    "{} / {}",
                    cleaner::human_size(s.disk_used),
                    cleaner::human_size(s.disk_total)
                ),
                theme::WARNING,
            );
            theme::stat_card(
                ui,
                &i18n::tr("Süreçler"),
                &format!("{}", s.process_count),
                &format!("{}: {:.2}", i18n::tr("Yük"), s.load_avg.0),
                theme::TEXT,
            );
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.button(i18n::tr("Yenile")).clicked() {
                self.refresh_health();
                self.refresh_perf();
                self.status_msg = i18n::tr("Durumu yenile");
            }
            if ui.button(i18n::tr("Doctor")).clicked() {
                self.tab = Tab::Report;
                self.doctor_report = Some(doctor::run_doctor());
            }
            if ui.button(i18n::tr("Önerileri gör →")).clicked() {
                self.tab = Tab::GameMode;
                self.game_subtab = GameSubTab::Recommendations;
                self.refresh_game_status();
            }
        });

        ui.add_space(10.0);
        ui.columns(2, |cols| {
            theme::card(&mut cols[0], |ui| {
                theme::subheading(ui, &i18n::tr("Öneriler"));
                if self.recs_overview.is_empty() {
                    theme::ok(ui, &i18n::tr("✓ Öneri yok — sistem optimize görünüyor."));
                } else {
                    let mut crit = 0;
                    let mut warn = 0;
                    let mut info = 0;
                    for r in &self.recs_overview {
                        match r.severity.as_str() {
                            "critical" => crit += 1,
                            "warn" => warn += 1,
                            _ => info += 1,
                        }
                    }
                    ui.label(i18n::tr_with(
                        "{crit} kritik, {warn} uyarı, {info} bilgi",
                        &[
                            ("crit", &crit.to_string()),
                            ("warn", &warn.to_string()),
                            ("info", &info.to_string()),
                        ],
                    ));
                    let session = self
                        .recs_overview
                        .iter()
                        .filter(|r| r.scope.is_session())
                        .count();
                    let persistent = self
                        .recs_overview
                        .iter()
                        .filter(|r| r.scope.is_persistent())
                        .count();
                    let scope_info = self
                        .recs_overview
                        .iter()
                        .filter(|r| r.scope.is_info())
                        .count();
                    ui.label(i18n::tr_with(
                        "{session} oturumluk, {persistent} kalıcı, {info} bilgi",
                        &[
                            ("session", &session.to_string()),
                            ("persistent", &persistent.to_string()),
                            ("info", &scope_info.to_string()),
                        ],
                    ));
                    ui.add_space(4.0);
                    for r in self.recs_overview.iter().take(6) {
                        let (icon, color) = match r.severity.as_str() {
                            "critical" => ("✗", theme::DANGER),
                            "warn" => ("!", theme::WARNING),
                            _ => ("i", theme::INFO),
                        };
                        let scope = match r.scope {
                            gameopt::RecommendationScope::Session => i18n::tr("Oturumluk"),
                            gameopt::RecommendationScope::Persistent => i18n::tr("Kalıcı"),
                            gameopt::RecommendationScope::Info => i18n::tr("Bilgi"),
                        };
                        ui.colored_label(color, format!("[{} · {}] {}", icon, scope, r.title));
                    }
                    if self.recs_overview.len() > 6 {
                        theme::muted(ui, &format!("+{} daha...", self.recs_overview.len() - 6));
                    }
                }
            });
            theme::card(&mut cols[1], |ui| {
                theme::subheading(ui, &i18n::tr("Son işlemler"));
                let entries = history::entries(8);
                if entries.is_empty() {
                    theme::muted(ui, &i18n::tr("(kayıt yok)"));
                }
                for e in entries {
                    let ts = chrono::DateTime::<chrono::Local>::from(
                        std::time::UNIX_EPOCH + std::time::Duration::from_secs_f64(e.ts),
                    );
                    let mark = if e.ok { "✓" } else { "✗" };
                    ui.label(format!(
                        "{} {}  {}",
                        mark,
                        ts.format("%m-%d %H:%M"),
                        e.action
                    ));
                }
            });
        });

        ui.add_space(10.0);
        theme::subheading(ui, &i18n::tr("Canlı Durum"));
        ui.label(self.game_status_text.clone());
    }

    fn ui_packages(&mut self, ui: &mut egui::Ui) {
        theme::heading(ui, &i18n::tr("Paketler / Kaldırma"));
        if let Some(pm) = &self.pkgmgr {
            ui.label(format!("{}: {}", i18n::tr("Paket yöneticisi"), pm.name()));
        }
        ui.horizontal(|ui| {
            if ui.button(i18n::tr("Yenile")).clicked() {
                self.refresh_packages();
            }
            ui.label(i18n::tr("Ara..."));
            ui.text_edit_singleline(&mut self.pkg_filter);
            if ui.button(i18n::tr("Tümünü seç")).clicked() {
                let filter = self.pkg_filter.to_lowercase();
                for p in &self.packages {
                    if !filter.is_empty() {
                        let hay = format!("{} {}", p.name, p.description).to_lowercase();
                        if !hay.contains(&filter) {
                            continue;
                        }
                    }
                    self.pkg_selected.insert(p.name.clone(), true);
                }
            }
            if ui.button(i18n::tr("Seçimi temizle")).clicked() {
                self.pkg_selected.clear();
            }
        });
        ui.horizontal(|ui| {
            ui.checkbox(
                &mut self.pkg_purge,
                i18n::tr("Yapılandırma + bağımlılıkları sil (-Rns / purge)"),
            );
            ui.checkbox(
                &mut self.pkg_cascade,
                i18n::tr("Bağımlı paketleri de kaldır (cascade)"),
            );
        });
        ui.label(&self.pkg_status);
        if !self.pkg_dep_info.is_empty() {
            theme::card(ui, |ui| {
                ui.label(&self.pkg_dep_info);
            });
        }

        ui.separator();
        let filter = self.pkg_filter.to_lowercase();
        egui::ScrollArea::vertical()
            .max_height(380.0)
            .show(ui, |ui| {
                egui::Grid::new("pkgs")
                    .striped(true)
                    .min_col_width(80.0)
                    .show(ui, |ui| {
                        ui.strong("");
                        ui.strong(i18n::tr("Ad"));
                        ui.strong(i18n::tr("Sürüm"));
                        ui.strong(i18n::tr("Boyut"));
                        ui.strong(i18n::tr("Açıklama"));
                        ui.end_row();
                        for p in &self.packages {
                            if !filter.is_empty() {
                                let hay = format!("{} {} {}", p.name, p.version, p.description)
                                    .to_lowercase();
                                if !hay.contains(&filter) {
                                    continue;
                                }
                            }
                            let mut sel = self.pkg_selected.get(&p.name).copied().unwrap_or(false);
                            if ui.checkbox(&mut sel, "").changed() {
                                self.pkg_selected.insert(p.name.clone(), sel);
                            }
                            ui.label(&p.name);
                            ui.label(&p.version);
                            ui.label(&p.size);
                            ui.label(&p.description);
                            ui.end_row();
                        }
                    });
            });

        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            if ui.button(i18n::tr("Seçilenleri kaldır")).clicked() {
                let to_remove = self.selected_packages();
                if to_remove.is_empty() {
                    self.pkg_status = i18n::tr("Lütfen kaldırılacak paket(ler)i seçin.");
                } else if let Some(pm) = &self.pkgmgr {
                    match pm.remove_command(&to_remove, self.pkg_purge, self.pkg_cascade) {
                        Ok(cmd) => self.remove_packages_async(to_remove, cmd.ops),
                        Err(e) => self.pkg_status = e,
                    }
                }
            }
            if ui.button(i18n::tr("Neye bağımlı?")).clicked() {
                let sel = self.selected_packages();
                if sel.len() != 1 {
                    self.pkg_dep_info = i18n::tr("Lütfen bir paket seçin.");
                } else if let Some(pm) = &self.pkgmgr {
                    match pm.why_depends_command(&sel[0]) {
                        Ok(cmd) => self.query_why_depends_async(cmd),
                        Err(e) => self.pkg_dep_info = e,
                    }
                }
            }
            if ui.button(i18n::tr("Yetim paketleri kaldır")).clicked() {
                if let Some(pm) = &self.pkgmgr {
                    let cmd = pm.autoremove_command();
                    self.autoremove_async(cmd.ops);
                }
            }
            if ui.button(i18n::tr("Paket önbelleğini temizle")).clicked() {
                if let Some(pm) = &self.pkgmgr {
                    let cmd = pm.clean_cache_command();
                    self.clean_pkg_cache_async(cmd.ops);
                }
            }
        });
    }

    fn ui_cleanup(&mut self, ui: &mut egui::Ui) {
        theme::heading(ui, &i18n::tr("Temizleme"));
        ui.horizontal(|ui| {
            if ui.button(i18n::tr("Tara (boyutları hesapla)")).clicked() {
                self.scan_cleanup();
            }
            if ui
                .button(i18n::tr("Akıllı seçim (≥50MB, root'suz)"))
                .clicked()
            {
                let mut n = 0usize;
                for i in 0..self.targets.len() {
                    if !self.targets[i].needs_root && self.target_sizes[i] >= 50 * 1024 * 1024 {
                        self.target_checked[i] = true;
                        n += 1;
                    }
                }
                self.clean_status = i18n::tr_with(
                    "Akıllı seçim: {n} hedef işaretlendi (≥50MB, root'suz).",
                    &[("n", &n.to_string())],
                );
            }
            if ui.button(i18n::tr("Tümünü seç")).clicked() {
                self.target_checked.fill(true);
            }
            if ui.button(i18n::tr("Seçimi temizle")).clicked() {
                self.target_checked.fill(false);
            }
        });
        ui.horizontal(|ui| {
            if ui.button(i18n::tr("Seçilenleri Temizle")).clicked() {
                self.cleanup_selected_async();
            }
        });
        ui.label(&self.clean_status);
        let total: u64 = self.target_sizes.iter().sum();
        ui.label(format!(
            "{}: {}",
            i18n::tr("Toplam"),
            cleaner::human_size(total)
        ));
        ui.separator();
        for i in 0..self.targets.len() {
            let t = &self.targets[i];
            let size = self.target_sizes[i];
            ui.horizontal(|ui| {
                ui.checkbox(&mut self.target_checked[i], &t.label);
                ui.label(egui::RichText::new(cleaner::human_size(size)).monospace());
                if t.needs_root {
                    theme::warn(ui, "(root)");
                }
            });
            theme::muted(ui, &t.description);
            ui.add_space(2.0);
        }
    }

    fn ui_startup(&mut self, ui: &mut egui::Ui) {
        theme::heading(ui, &i18n::tr("Başlangıç"));
        ui.horizontal(|ui| {
            if ui.button(i18n::tr("Yenile")).clicked() {
                self.refresh_startup();
            }
            ui.checkbox(
                &mut self.show_systemd,
                i18n::tr("systemd user servislerini de göster"),
            );
            if self.show_systemd && self.systemd_entries.is_empty() {
                self.systemd_entries = autostart::list_systemd_user_units();
            }
        });
        ui.separator();
        theme::subheading(ui, "XDG Autostart");
        let mut changed = None;
        egui::Grid::new("xdg").striped(true).show(ui, |ui| {
            ui.strong(i18n::tr("Aktif"));
            ui.strong(i18n::tr("Ad"));
            ui.strong(i18n::tr("Komut"));
            ui.end_row();
            for (idx, e) in self.xdg_entries.iter().enumerate() {
                let mut en = e.enabled;
                if ui.checkbox(&mut en, "").changed() {
                    changed = Some((idx, en));
                }
                ui.label(&e.name);
                ui.label(&e.exec_cmd);
                ui.end_row();
            }
        });
        if let Some((idx, en)) = changed {
            let e = self.xdg_entries[idx].clone();
            match autostart::set_xdg_enabled(&e, en) {
                Ok(_) => {
                    history::record("Autostart", &format!("{} -> {}", e.name, en), true);
                    self.refresh_startup();
                }
                Err(err) => {
                    self.status_msg = err;
                }
            }
        }

        if self.show_systemd {
            ui.add_space(10.0);
            theme::subheading(ui, "systemd --user");
            let mut s_changed: Option<(usize, bool)> = None;
            egui::Grid::new("sysd").striped(true).show(ui, |ui| {
                ui.strong(i18n::tr("Aktif"));
                ui.strong(i18n::tr("Ad"));
                ui.strong(i18n::tr("Durum"));
                ui.end_row();
                for (idx, e) in self.systemd_entries.iter().enumerate() {
                    let mut en = e.enabled;
                    if ui.checkbox(&mut en, "").changed() {
                        s_changed = Some((idx, en));
                    }
                    ui.label(&e.name);
                    ui.label(&e.comment);
                    ui.end_row();
                }
            });
            if let Some((idx, en)) = s_changed {
                let name = self.systemd_entries[idx].name.clone();
                match autostart::set_systemd_enabled(&name, en) {
                    Ok(_) => {
                        history::record("systemd user", &format!("{} -> {}", name, en), true);
                        self.refresh_startup();
                    }
                    Err(err) => {
                        self.status_msg = err;
                    }
                }
            }
        }
    }

    fn ui_performance(&mut self, ui: &mut egui::Ui) {
        theme::heading(ui, &i18n::tr("Performans"));
        ui.horizontal(|ui| {
            if ui.button(i18n::tr("Yenile")).clicked() {
                self.refresh_perf();
            }
            ui.label(i18n::tr("Süreç ara:"));
            ui.text_edit_singleline(&mut self.proc_filter);
        });
        let s = self.perf.clone();
        theme::card(ui, |ui| {
            ui.label(format!(
                "CPU: {:.0}%  {:.0} MHz  {:.1}°C",
                s.cpu_percent, s.cpu_freq_mhz, s.cpu_temp_c
            ));
            ui.add(
                egui::ProgressBar::new((s.cpu_percent / 100.0).clamp(0.0, 1.0))
                    .text(format!("CPU {:.0}%", s.cpu_percent)),
            );
            ui.label(format!(
                "RAM: {} / {} ({:.0}%)",
                cleaner::human_size(s.mem_used),
                cleaner::human_size(s.mem_total),
                s.mem_percent
            ));
            ui.add(
                egui::ProgressBar::new((s.mem_percent / 100.0).clamp(0.0, 1.0))
                    .text(format!("RAM {:.0}%", s.mem_percent)),
            );
            ui.label(format!(
                "Swap: {} / {} ({:.0}%)",
                cleaner::human_size(s.swap_used),
                cleaner::human_size(s.swap_total),
                s.swap_percent
            ));
            ui.add(
                egui::ProgressBar::new((s.swap_percent / 100.0).clamp(0.0, 1.0))
                    .text(format!("Swap {:.0}%", s.swap_percent)),
            );
            ui.label(format!(
                "Disk /: {} / {} ({:.0}%)",
                cleaner::human_size(s.disk_used),
                cleaner::human_size(s.disk_total),
                s.disk_percent
            ));
            ui.add(
                egui::ProgressBar::new((s.disk_percent / 100.0).clamp(0.0, 1.0))
                    .text(format!("Disk {:.0}%", s.disk_percent)),
            );
            ui.label(format!(
                "Load: {:.2} {:.2} {:.2} | Uptime: {} | Processes: {}",
                s.load_avg.0,
                s.load_avg.1,
                s.load_avg.2,
                perfmon::format_uptime(perfmon::uptime_seconds()),
                s.process_count
            ));
            ui.label(i18n::tr_with(
                "Ağ: ↓ {down}/s  ↑ {up}/s | Disk I/O: R {read}/s  W {write}/s",
                &[
                    ("down", &cleaner::human_size(s.net_recv_rate as u64)),
                    ("up", &cleaner::human_size(s.net_sent_rate as u64)),
                    ("read", &cleaner::human_size(s.disk_read_rate as u64)),
                    ("write", &cleaner::human_size(s.disk_write_rate as u64)),
                ],
            ));
            if s.gpu_busy > 0.0 || s.gpu_mem_total > 0 || !s.gpu_name.is_empty() {
                ui.label(format!(
                    "GPU: {:.0}% {:.0}°C VRAM {}/{} {}",
                    s.gpu_busy,
                    s.gpu_temp_c,
                    cleaner::human_size(s.gpu_mem_used),
                    cleaner::human_size(s.gpu_mem_total),
                    s.gpu_name
                ));
            }
        });

        ui.add_space(8.0);
        theme::subheading(ui, &i18n::tr("En çok bellek kullanan süreçler"));
        let filter = self.proc_filter.to_lowercase();
        egui::ScrollArea::vertical()
            .max_height(360.0)
            .show(ui, |ui| {
                egui::Grid::new("procs").striped(true).show(ui, |ui| {
                    ui.strong("PID");
                    ui.strong(i18n::tr("Ad"));
                    ui.strong(i18n::tr("Kullanıcı"));
                    ui.strong("RAM %");
                    ui.strong("RSS");
                    ui.end_row();
                    for p in &self.procs {
                        if !filter.is_empty() {
                            let hay = format!("{} {} {}", p.pid, p.name, p.username).to_lowercase();
                            if !hay.contains(&filter) {
                                continue;
                            }
                        }
                        ui.label(p.pid.to_string());
                        ui.label(&p.name);
                        ui.label(&p.username);
                        ui.label(format!("{:.1}", p.memory_percent));
                        ui.label(cleaner::human_size(p.rss));
                        ui.end_row();
                    }
                });
            });
    }

    fn ui_gamemode(&mut self, ui: &mut egui::Ui) {
        theme::heading(ui, &i18n::tr("Oyun Modu"));
        ui.horizontal_wrapped(|ui| {
            if ui.button(i18n::tr("Durumu yenile")).clicked() {
                self.refresh_game_status();
            }
            let subs = [
                (GameSubTab::Recommendations, "Öneriler"),
                (GameSubTab::CpuPower, "CPU & Güç"),
                (GameSubTab::MemoryNetwork, "Bellek & Ağ"),
                (GameSubTab::GpuDesktop, "GPU & Masaüstü"),
                (GameSubTab::ToolsServices, "Araçlar & Servisler"),
                (GameSubTab::ProfilesSnapshots, "Profiller & Snapshot"),
                (GameSubTab::Discovery, "Sistem Analizi"),
                (GameSubTab::Benchmark, "Kıyaslama"),
                (GameSubTab::Monitor, "Gözlem"),
                (GameSubTab::Sessions, "Oturumlar"),
                (GameSubTab::Isolation, "CPU İzolasyonu"),
                (GameSubTab::Irq, "IRQ Yönlendirme"),
            ];
            for (t, label) in subs {
                if ui
                    .selectable_label(self.game_subtab == t, i18n::tr(label))
                    .clicked()
                {
                    self.game_subtab = t;
                }
            }
        });
        ui.separator();
        if !self.game_status_text.is_empty() {
            theme::muted(ui, &self.game_status_text);
            ui.add_space(6.0);
        }

        match self.game_subtab {
            GameSubTab::Recommendations => {
                let recs_now = self
                    .game_status
                    .clone()
                    .map(|st| gameopt::recommended_for_competitive_fps(&st))
                    .unwrap_or_else(|| self.recs.clone());
                let session_cmds =
                    gameopt::commands_for_scope(&recs_now, gameopt::RecommendationScope::Session);
                let persistent_cmds = gameopt::commands_for_scope(
                    &recs_now,
                    gameopt::RecommendationScope::Persistent,
                );
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_enabled(
                            !session_cmds.is_empty(),
                            egui::Button::new(i18n::tr_with(
                                "Oturumluk önerileri uygula ({n})",
                                &[("n", &session_cmds.len().to_string())],
                            )),
                        )
                        .clicked()
                    {
                        self.apply_recommendations_async(
                            session_cmds.clone(),
                            "Oturumluk öneriler",
                            "",
                        );
                    }
                    if ui
                        .add_enabled(
                            !persistent_cmds.is_empty(),
                            egui::Button::new(i18n::tr_with(
                                "Kalıcı önerileri uygula ({n})",
                                &[("n", &persistent_cmds.len().to_string())],
                            )),
                        )
                        .clicked()
                    {
                        self.apply_recommendations_async(
                            persistent_cmds.clone(),
                            "Kalıcı öneriler",
                            "",
                        );
                    }
                });
                theme::muted(
                    ui,
                    &i18n::tr("Oturumluk: bu oturumda etkin, yeniden başlatmada sıfırlanır."),
                );
                theme::muted(
                    ui,
                    &i18n::tr("Kalıcı: yapılandırmaya yazılır, yeniden başlatmada korunur."),
                );
                ui.add_space(4.0);
                if recs_now.is_empty() {
                    theme::ok(ui, &i18n::tr("✓ Öneri yok — sistem optimize görünüyor."));
                } else {
                    for r in recs_now {
                        let color = match r.severity.as_str() {
                            "critical" => theme::DANGER,
                            "warn" => theme::WARNING,
                            _ => theme::INFO,
                        };
                        let (scope_label, scope_color) = match r.scope {
                            gameopt::RecommendationScope::Session => {
                                (i18n::tr("Oturumluk"), theme::INFO)
                            }
                            gameopt::RecommendationScope::Persistent => {
                                (i18n::tr("Kalıcı"), theme::SUCCESS)
                            }
                            gameopt::RecommendationScope::Info => (i18n::tr("Bilgi"), theme::MUTED),
                        };
                        theme::card(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.colored_label(
                                    color,
                                    format!("[{}] {}", r.severity.to_uppercase(), r.title),
                                );
                                ui.colored_label(scope_color, format!("· {scope_label}"));
                            });
                            ui.label(&r.rationale);
                            let cmd_count = r.commands.iter().filter(|c| !c.ops.is_empty()).count();
                            ui.horizontal_wrapped(|ui| {
                                theme::muted(
                                    ui,
                                    &i18n::tr_with(
                                        "{n} komut/adım",
                                        &[("n", &cmd_count.to_string())],
                                    ),
                                );
                                if !r.commands.is_empty()
                                    && ui.button(i18n::tr("Bu öneriyi uygula")).clicked()
                                {
                                    self.apply_recommendations_async(
                                        r.commands.clone(),
                                        "Öneri",
                                        &r.title,
                                    );
                                }
                            });
                        });
                    }
                }
            }
            GameSubTab::CpuPower => {
                if let Some(st) = self.game_status.clone() {
                    theme::card(ui, |ui| {
                        theme::subheading(ui, &i18n::tr("CPU & Güç"));
                        ui.label(format!("{}: {}", i18n::tr("CPU sürücüsü"), st.cpu_driver));
                        ui.label(format!("{}: {}", i18n::tr("Governor"), st.cpu_governor));
                        ui.label(format!("EPP: {}", st.epp));
                        ui.label(format!("{}: {}", i18n::tr("Güç profili"), st.power_profile));
                        ui.horizontal(|ui| {
                            if ui.button("Governor: performance").clicked() {
                                let cmd = gameopt::cmd_set_governor("performance");
                                self.apply_ops(&cmd.ops, "CPU governor", "performance");
                                self.refresh_game_status();
                            }
                            if ui.button("EPP: performance").clicked() {
                                let cmd = gameopt::cmd_set_epp("performance");
                                self.apply_ops(&cmd.ops, "EPP", "performance");
                                self.refresh_game_status();
                            }
                        });
                        ui.horizontal(|ui| {
                            if ui.button(i18n::tr("Güç profili: performance")).clicked() {
                                self.apply_power_profile("performance");
                            }
                            if ui.button(i18n::tr("Güç profili: balanced")).clicked() {
                                self.apply_power_profile("balanced");
                            }
                        });
                    });
                } else {
                    theme::muted(ui, &i18n::tr("Hesaplanıyor..."));
                }
            }
            GameSubTab::MemoryNetwork => {
                if let Some(st) = self.game_status.clone() {
                    theme::card(ui, |ui| {
                        theme::subheading(ui, &i18n::tr("Bellek & Ağ"));
                        ui.label(format!("Swappiness: {}", st.swappiness));
                        ui.label(format!("vm.max_map_count: {}", st.vm_max_map_count));
                        ui.label(format!("THP: {}", st.thp));
                        ui.label(format!("TCP: {} / {}", st.tcp_cc, st.tcp_qdisc));
                        ui.label(format!(
                            "zram: {}  zswap: {}",
                            if st.zram_active { "aktif" } else { "kapalı" },
                            if st.zswap_enabled { "aktif" } else { "kapalı" }
                        ));
                        ui.horizontal(|ui| {
                            if ui.button("Swappiness 10").clicked() {
                                let cmd = gameopt::cmd_set_swappiness(10, true);
                                self.apply_ops(&cmd.ops, "Swappiness", "10");
                                self.refresh_game_status();
                            }
                            if ui.button("Swappiness 180 (zram)").clicked() {
                                let cmd = gameopt::cmd_set_swappiness(180, true);
                                self.apply_ops(&cmd.ops, "Swappiness", "180");
                                self.refresh_game_status();
                            }
                            if ui.button("THP madvise").clicked() {
                                let cmd = gameopt::cmd_set_thp("madvise");
                                self.apply_ops(&cmd.ops, "THP", "madvise");
                                self.refresh_game_status();
                            }
                        });
                        ui.horizontal(|ui| {
                            if ui.button(i18n::tr("BBR + fq etkinleştir")).clicked() {
                                let cmd = gameopt::cmd_enable_bbr(true);
                                self.apply_ops(&cmd.ops, "TCP BBR", "enable");
                                self.refresh_game_status();
                            }
                            if ui.button("vm.max_map_count=1048576").clicked() {
                                let cmd =
                                    gameopt::cmd_sysctl(&[("vm.max_map_count", "1048576")], true);
                                self.apply_ops(&cmd.ops, "max_map_count", "1048576");
                                self.refresh_game_status();
                            }
                        });
                        ui.horizontal(|ui| {
                            if ui.button(i18n::tr("zram kur")).clicked() {
                                let cmd = gameopt::cmd_setup_zram();
                                self.apply_ops(&cmd.ops, "zram", "setup");
                                self.refresh_game_status();
                            }
                            if ui
                                .button(i18n::tr("Abrek sysctl ayarlarını geri al"))
                                .clicked()
                            {
                                let cmd = gameopt::cmd_revert_sysctl();
                                self.apply_ops(&cmd.ops, "sysctl revert", "abrek");
                                self.refresh_game_status();
                            }
                        });
                    });
                }
            }
            GameSubTab::GpuDesktop => {
                if let Some(st) = self.game_status.clone() {
                    theme::card(ui, |ui| {
                        theme::subheading(ui, &i18n::tr("GPU & Masaüstü"));
                        ui.label(format!("GPU: {} {}", st.gpu_vendor, st.gpu_name));
                        ui.label(format!("AMD GPU level: {}", st.amd_gpu_level));
                        ui.label(format!("AMD 3D V-Cache: {}", st.amd_x3d_mode));
                        ui.label(format!(
                            "Compositor: {} / DE: {}",
                            st.compositor, st.desktop_env
                        ));
                        ui.label(format!(
                            "KWin AllowTearing: {} | LatencyPolicy: {}",
                            st.kwin_allow_tearing, st.kwin_latency_policy
                        ));
                        ui.horizontal(|ui| {
                            if ui.button(i18n::tr("AMD GPU: high")).clicked() {
                                let cmd = gameopt::cmd_amd_gpu_perf_level("high");
                                self.apply_ops(&cmd.ops, "AMD GPU", "high");
                                self.refresh_game_status();
                            }
                            if ui.button(i18n::tr("AMD GPU: auto")).clicked() {
                                let cmd = gameopt::cmd_amd_gpu_perf_level("auto");
                                self.apply_ops(&cmd.ops, "AMD GPU", "auto");
                                self.refresh_game_status();
                            }
                            if ui.button(i18n::tr("NVIDIA maksimum performans")).clicked() {
                                let cmd = gameopt::cmd_nvidia_max_perf();
                                self.apply_raw_command(cmd, "NVIDIA", "max perf");
                                self.refresh_game_status();
                            }
                        });
                        if st.is_kde() {
                            ui.horizontal(|ui| {
                                if ui.button(i18n::tr("KWin AllowTearing Aç")).clicked() {
                                    let cmd = gameopt::cmd_kwin_allow_tearing(true);
                                    self.apply_system_command(cmd, "KWin AllowTearing", "true");
                                    self.refresh_game_status();
                                }
                                if ui.button(i18n::tr("KWin AllowTearing Kapat")).clicked() {
                                    let cmd = gameopt::cmd_kwin_allow_tearing(false);
                                    self.apply_system_command(cmd, "KWin AllowTearing", "false");
                                    self.refresh_game_status();
                                }
                                if ui
                                    .button(i18n::tr("KWin LatencyPolicy: ExtremelyLow"))
                                    .clicked()
                                {
                                    let cmd = gameopt::cmd_kwin_latency_policy("ExtremelyLow");
                                    self.apply_system_command(
                                        cmd,
                                        "KWin LatencyPolicy",
                                        "ExtremelyLow",
                                    );
                                    self.refresh_game_status();
                                }
                            });
                        }
                    });
                }
            }
            GameSubTab::ToolsServices => {
                if let Some(st) = self.game_status.clone() {
                    theme::card(ui, |ui| {
                        theme::subheading(ui, &i18n::tr("Araçlar & Servisler"));
                        ui.label(format!(
                            "gamemode: {} | gamescope: {} | mangohud: {}",
                            st.has_gamemode, st.has_gamescope, st.has_mangohud
                        ));
                        ui.label(format!(
                            "scx_loader: {} | ananicy-cpp: {}",
                            st.has_scx_loader, st.has_ananicy_cpp
                        ));
                        ui.label(format!(
                            "scx_loader service: {} | ananicy: {} | ppd: {}",
                            st.scx_loader_service, st.ananicy_service, st.ppd_service
                        ));
                        ui.horizontal(|ui| {
                            if ui.button(i18n::tr("scx_bpfland Gaming")).clicked() {
                                let cmd = gameopt::cmd_scx_set_scheduler("scx_bpfland", "gaming");
                                self.apply_ops(&cmd.ops, "SCX", "bpfland");
                                self.refresh_game_status();
                            }
                            if ui.button(i18n::tr("scx scheduler'i kapat")).clicked() {
                                let cmd = gameopt::cmd_scx_stop();
                                self.apply_ops(&cmd.ops, "SCX", "stop");
                                self.refresh_game_status();
                            }
                            if ui.button(i18n::tr("PipeWire RT önceliği")).clicked() {
                                let cmd = gameopt::cmd_pipewire_rt();
                                self.apply_ops(&cmd.ops, "PipeWire", "rt");
                                self.refresh_game_status();
                            }
                        });
                        ui.horizontal(|ui| {
                            if ui.button(i18n::tr("MangoHud kur")).clicked() {
                                let cmd = gameopt::install_packages_command(&["mangohud".into()]);
                                self.apply_raw_ops(&cmd.ops, "Paket kur", "mangohud");
                                self.refresh_game_status();
                            }
                            if ui.button(i18n::tr("GameMode kur")).clicked() {
                                let cmd = gameopt::install_packages_command(&["gamemode".into()]);
                                self.apply_raw_ops(&cmd.ops, "Paket kur", "gamemode");
                                self.refresh_game_status();
                            }
                            if ui.button(i18n::tr("Gamescope kur")).clicked() {
                                let cmd = gameopt::install_packages_command(&["gamescope".into()]);
                                self.apply_raw_ops(&cmd.ops, "Paket kur", "gamescope");
                                self.refresh_game_status();
                            }
                        });
                    });
                }
                ui.add_space(8.0);
                theme::subheading(ui, &i18n::tr("Oyun için gereksiz servisler"));
                for i in 0..self.service_statuses.len() {
                    let s = &self.service_statuses[i];
                    ui.horizontal(|ui| {
                        if s.available {
                            ui.checkbox(&mut self.service_checked[i], &s.def.name);
                        } else {
                            ui.label(format!("{} ({})", s.def.name, i18n::tr("Bu sistemde yok")));
                        }
                        theme::muted(ui, &s.detail);
                    });
                    theme::muted(ui, &s.def.description);
                }
                ui.horizontal(|ui| {
                    if ui.button(i18n::tr("Seçilenleri kapat")).clicked() {
                        self.apply_services(false);
                    }
                    if ui.button(i18n::tr("Seçilenleri aç")).clicked() {
                        self.apply_services(true);
                    }
                });
            }
            GameSubTab::ProfilesSnapshots => self.ui_profiles_snapshots(ui),
            GameSubTab::Discovery => self.ui_discovery(ui),
            GameSubTab::Benchmark => {
                let status = &mut self.status_msg;
                self.oyunmodu_panels.ui_benchmark(ui, status);
            }
            GameSubTab::Monitor => {
                let status = &mut self.status_msg;
                self.oyunmodu_panels.ui_monitor(ui, status);
            }
            GameSubTab::Sessions => {
                let status = &mut self.status_msg;
                self.oyunmodu_panels.ui_sessions(ui, status);
            }
            GameSubTab::Isolation => {
                let status = &mut self.status_msg;
                self.oyunmodu_panels.ui_isolation(ui, status);
            }
            GameSubTab::Irq => {
                let status = &mut self.status_msg;
                self.oyunmodu_panels.ui_irq(ui, status);
            }
        }
    }

    fn ui_discovery(&mut self, ui: &mut egui::Ui) {
        if self.discovery_report.is_none() {
            self.discovery_report = Some(oyunmodu::discover::DiscoveryReport::collect());
        }
        ui.horizontal(|ui| {
            if ui.button(i18n::tr("Yenile")).clicked() {
                self.discovery_report = Some(oyunmodu::discover::DiscoveryReport::collect());
                self.status_msg = i18n::tr("Keşif raporu yenilendi");
            }
            theme::muted(
                ui,
                &i18n::tr("0. aşama keşif — salt okunur, hiçbir ayar değiştirilmez."),
            );
        });
        let Some(report) = self.discovery_report.clone() else {
            return;
        };

        let mut export_clicked = false;
        ui.horizontal_wrapped(|ui| {
            let mut json_view = self.discovery_json;
            if ui
                .checkbox(&mut json_view, i18n::tr("JSON görünümü"))
                .changed()
            {
                self.discovery_json = json_view;
            }
            if ui.button(i18n::tr("Raporu dışa aktar...")).clicked() {
                export_clicked = true;
            }
        });
        if export_clicked {
            let content = if self.discovery_json {
                report.to_json_pretty()
            } else {
                report.format_text()
            };
            let ext = if self.discovery_json { "json" } else { "txt" };
            self.oyunmodu_panels
                .open_discovery_export(format!("sistem-analizi.{ext}"), content);
        }

        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            let smt = if report.topology.smt_enabled {
                (i18n::tr("SMT: açık"), theme::INFO)
            } else {
                (i18n::tr("SMT: kapalı"), theme::MUTED)
            };
            theme::pill(ui, &smt.0, smt.1, theme::INPUT);
            theme::pill(
                ui,
                &format!(
                    "cgroup v2: {}",
                    if report.cgroup.v2 {
                        i18n::tr("var")
                    } else {
                        i18n::tr("yok")
                    }
                ),
                if report.cgroup.v2 {
                    theme::SUCCESS
                } else {
                    theme::DANGER
                },
                theme::INPUT,
            );
            let cpuset = report.cgroup.controllers.iter().any(|c| c == "cpuset");
            theme::pill(
                ui,
                &format!(
                    "cpuset: {}",
                    if cpuset {
                        i18n::tr("var")
                    } else {
                        i18n::tr("yok")
                    }
                ),
                if cpuset {
                    theme::SUCCESS
                } else {
                    theme::WARNING
                },
                theme::INPUT,
            );
            if report.sched_ext.supported {
                theme::pill(
                    ui,
                    &format!(
                        "sched_ext: {}",
                        report.sched_ext.state.as_deref().unwrap_or("?")
                    ),
                    theme::INFO,
                    theme::INPUT,
                );
            } else {
                theme::pill(ui, &i18n::tr("sched_ext: yok"), theme::MUTED, theme::INPUT);
            }
            let gm_color = if report.gamemode.installed {
                theme::SUCCESS
            } else {
                theme::WARNING
            };
            theme::pill(
                ui,
                &format!(
                    "GameMode: {}",
                    if report.gamemode.installed {
                        i18n::tr("var")
                    } else {
                        i18n::tr("yok")
                    }
                ),
                gm_color,
                theme::INPUT,
            );
            theme::pill(
                ui,
                &format!(
                    "MangoHud: {}",
                    if report.gamemode.mangohud {
                        i18n::tr("var")
                    } else {
                        i18n::tr("yok")
                    }
                ),
                if report.gamemode.mangohud {
                    theme::SUCCESS
                } else {
                    theme::WARNING
                },
                theme::INPUT,
            );
            if report.irqbalance.installed {
                theme::pill(
                    ui,
                    &format!(
                        "irqbalance: {}",
                        report.irqbalance.service.as_deref().unwrap_or("?")
                    ),
                    if report.irqbalance.running {
                        theme::WARNING
                    } else {
                        theme::INFO
                    },
                    theme::INPUT,
                );
            } else {
                theme::pill(ui, &i18n::tr("irqbalance: yok"), theme::MUTED, theme::INPUT);
            }
        });
        ui.add_space(8.0);

        ui.columns(2, |cols| {
            cols[0].vertical(|ui| {
                theme::card(ui, |ui| {
                    theme::subheading(ui, &i18n::tr("Sistem & Topoloji"));
                    ui.label(
                        egui::RichText::new(&report.system.cpu_model)
                            .strong()
                            .color(theme::TEXT),
                    );
                    theme::muted(
                        ui,
                        &format!(
                            "{} · {} {} · {}",
                            report.system.distro,
                            i18n::tr("çekirdek"),
                            report.system.kernel,
                            report.system.hostname
                        ),
                    );
                    let t = &report.topology;
                    ui.label(format!(
                        "{}: {} / {} · {} {}",
                        i18n::tr("Mantıksal / fiziksel çekirdek"),
                        t.logical_cpus,
                        t.physical_cores,
                        t.packages,
                        i18n::tr("paket")
                    ));
                    ui.label(format!(
                        "SMT: {} · {}: {} · X3D: {}",
                        if t.smt_enabled {
                            i18n::tr("açık")
                        } else {
                            i18n::tr("kapalı")
                        },
                        i18n::tr("Hibrit P/E"),
                        if t.hybrid {
                            i18n::tr("evet")
                        } else {
                            i18n::tr("hayır")
                        },
                        if t.x3d.supported {
                            t.x3d.mode.clone().unwrap_or_else(|| i18n::tr("destekli"))
                        } else {
                            i18n::tr("yok")
                        }
                    ));
                    if t.hybrid {
                        ui.label(format!(
                            "P: {} · E: {}",
                            oyunmodu::topology::format_cpu_list(&t.performance_cpus),
                            oyunmodu::topology::format_cpu_list(&t.efficiency_cpus)
                        ));
                    } else if !t.online_cpus.is_empty() {
                        ui.label(format!(
                            "{}: {}",
                            i18n::tr("Çekirdekler"),
                            oyunmodu::topology::format_cpu_list(&t.online_cpus)
                        ));
                    }
                    for cache in &t.l3_caches {
                        theme::muted(
                            ui,
                            &format!(
                                "L3: {} (CPU {})",
                                cache.size,
                                oyunmodu::topology::format_cpu_list(&cache.shared_cpus)
                            ),
                        );
                    }
                    if let Some(kb) = report.system.memory_total_kb {
                        ui.label(format!(
                            "{}: {:.1} GiB",
                            i18n::tr("Bellek"),
                            kb as f64 / 1024.0 / 1024.0
                        ));
                    }
                });
                ui.add_space(10.0);
                theme::card(ui, |ui| {
                    theme::subheading(ui, &i18n::tr("Çekirdek & Zamanlayıcı"));
                    ui.label(format!(
                        "cgroup v2: {}{}",
                        if report.cgroup.v2 {
                            i18n::tr("evet")
                        } else {
                            i18n::tr("hayır")
                        },
                        if report.cgroup.controllers.is_empty() {
                            String::new()
                        } else {
                            format!(" ({})", report.cgroup.controllers.join(" "))
                        }
                    ));
                    if report.sched_ext.supported {
                        ui.label(format!(
                            "sched_ext: {} · {}: {} · {}: {}",
                            i18n::tr("destekleniyor"),
                            i18n::tr("durum"),
                            report.sched_ext.state.as_deref().unwrap_or("?"),
                            i18n::tr("çalışan"),
                            report.sched_ext.running_ops.as_deref().unwrap_or("-")
                        ));
                        if !report.sched_ext.tools.is_empty() {
                            theme::muted(
                                ui,
                                &format!("scx: {}", report.sched_ext.tools.join(", ")),
                            );
                        }
                    } else {
                        theme::warn(ui, &i18n::tr("sched_ext desteklenmiyor"));
                    }
                    ui.label(format!(
                        "irqbalance: {} · {}: {} · {}: {}",
                        if report.irqbalance.installed {
                            i18n::tr("kurulu")
                        } else {
                            i18n::tr("kurulu değil")
                        },
                        i18n::tr("servis"),
                        report.irqbalance.service.as_deref().unwrap_or("-"),
                        i18n::tr("çalışıyor"),
                        if report.irqbalance.running {
                            i18n::tr("evet")
                        } else {
                            i18n::tr("hayır")
                        }
                    ));
                    ui.label(format!(
                        "GameMode: {} · {}: {} · {}: {}",
                        if report.gamemode.installed {
                            i18n::tr("kurulu")
                        } else {
                            i18n::tr("kurulu değil")
                        },
                        i18n::tr("servis"),
                        report.gamemode.service.as_deref().unwrap_or("-"),
                        i18n::tr("çalışıyor"),
                        if report.gamemode.running {
                            i18n::tr("evet")
                        } else {
                            i18n::tr("hayır")
                        }
                    ));
                    if !report.system.steam_dirs.is_empty() {
                        theme::muted(
                            ui,
                            &format!("Steam: {}", report.system.steam_dirs.join(", ")),
                        );
                    }
                });
                ui.add_space(10.0);
                theme::card(ui, |ui| {
                    theme::subheading(ui, &i18n::tr("Araçlar"));
                    ui.horizontal_wrapped(|ui| {
                        for (name, path) in &report.tools {
                            let installed = path.is_some();
                            theme::pill(
                                ui,
                                &format!("{} {}", if installed { "●" } else { "○" }, name),
                                if installed {
                                    theme::SUCCESS
                                } else {
                                    theme::MUTED
                                },
                                theme::INPUT,
                            );
                        }
                    });
                    ui.add_space(4.0);
                    theme::muted(ui, &i18n::tr("Komut satırı: oyunmodu kesif [--json]"));
                });
            });
            cols[1].vertical(|ui| {
                theme::card(ui, |ui| {
                    theme::subheading(ui, &i18n::tr("GPU & Kesmeler"));
                    if report.gpus.is_empty() {
                        theme::warn(ui, &i18n::tr("PCI GPU bulunamadı."));
                    }
                    for g in &report.gpus {
                        ui.label(
                            egui::RichText::new(format!("{} · {}", g.address, g.vendor_label()))
                                .strong()
                                .color(theme::TEXT),
                        );
                        theme::muted(
                            ui,
                            &format!(
                                "[{}:{}] · {}: {} · IRQ {}",
                                g.vendor_id,
                                g.device_id,
                                i18n::tr("sürücü"),
                                g.driver.as_deref().unwrap_or("-"),
                                g.irq
                                    .map(|n| n.to_string())
                                    .unwrap_or_else(|| "-".to_string())
                            ),
                        );
                    }
                    if !report.irqs.categories.is_empty() {
                        ui.add_space(6.0);
                        egui::Grid::new("discovery_irq_categories")
                            .num_columns(3)
                            .striped(true)
                            .spacing([16.0, 4.0])
                            .show(ui, |ui| {
                                ui.label(egui::RichText::new(i18n::tr("Kesme türü")).strong());
                                ui.label(egui::RichText::new(i18n::tr("Hat")).strong());
                                ui.label(egui::RichText::new(i18n::tr("Kesme")).strong());
                                ui.end_row();
                                for cat in &report.irqs.categories {
                                    ui.label(cat.kind.label());
                                    ui.label(cat.lines.to_string());
                                    ui.label(cat.total.to_string());
                                    ui.end_row();
                                }
                            });
                    }
                    if !report.irqs.notable.is_empty() {
                        ui.add_space(6.0);
                        ui.label(egui::RichText::new(i18n::tr("Öne çıkan hatlar")).strong());
                        for l in report.irqs.notable.iter().take(8) {
                            let kinds: Vec<&str> = l.kinds.iter().map(|k| k.label()).collect();
                            let irq_txt = l
                                .irq
                                .map(|n| n.to_string())
                                .unwrap_or_else(|| l.name.clone());
                            theme::muted(
                                ui,
                                &format!(
                                    "IRQ {} [{}] {} — {}",
                                    irq_txt,
                                    kinds.join("+"),
                                    l.total,
                                    l.labels
                                ),
                            );
                        }
                    }
                });
                ui.add_space(10.0);
                theme::card(ui, |ui| {
                    theme::subheading(ui, &i18n::tr("Ölçüm Planı (CPU vs GPU)"));
                    for (i, step) in report.bottleneck_guide.iter().enumerate() {
                        ui.label(format!("{}. {}", i + 1, step));
                    }
                });
                ui.add_space(10.0);
                theme::card(ui, |ui| {
                    theme::subheading(ui, &i18n::tr("Bulgular"));
                    for n in &report.notes {
                        let lower = n.to_lowercase();
                        let color = if lower.contains("sanal gpu")
                            || lower.contains("paylaşılıyor")
                            || lower.contains("kurulu değil")
                            || lower.contains("desteklenmiyor")
                            || lower.contains("yok;")
                        {
                            theme::WARNING
                        } else if lower.contains("uygun") || lower.contains("mevcut") {
                            theme::SUCCESS
                        } else {
                            theme::TEXT
                        };
                        ui.colored_label(color, format!("• {}", n));
                    }
                });
            });
        });
    }

    fn ui_profiles_snapshots(&mut self, ui: &mut egui::Ui) {
        theme::subheading(ui, &i18n::tr("Profiller"));
        ui.horizontal(|ui| {
            ui.label(i18n::tr("Profil adı:"));
            ui.text_edit_singleline(&mut self.profile_name);
            if ui.button(i18n::tr("Mevcut durumu kaydet")).clicked() {
                if let Some(st) = self.game_status.clone() {
                    let mut p = profiles::capture_from_status(&st);
                    let name = if self.profile_name.trim().is_empty() {
                        "profil".into()
                    } else {
                        self.profile_name.trim().to_string()
                    };
                    p.name = name.clone();
                    self.profiles.insert(name, p);
                    match profiles::save_all(&self.profiles) {
                        Ok(()) => {
                            history::record("Profil kaydet", &self.profile_name, true);
                            self.status_msg = format!("✓ {}", i18n::tr("Profil kaydedildi"));
                        }
                        Err(e) => self.status_msg = format!("✗ {}", e),
                    }
                }
            }
        });
        let names: Vec<String> = self.profiles.keys().cloned().collect();
        egui::ComboBox::from_id_source("profile_sel")
            .selected_text(self.selected_profile.clone())
            .show_ui(ui, |ui| {
                for n in &names {
                    if ui
                        .selectable_label(self.selected_profile == *n, n)
                        .clicked()
                    {
                        self.selected_profile = n.clone();
                    }
                }
            });
        if let Some(p) = self.profiles.get(&self.selected_profile) {
            theme::muted(
                ui,
                &format!(
                    "Governor: {} | EPP: {} | PPD: {} | Swappiness: {:?} | THP: {} | BBR: {}",
                    p.governor, p.epp, p.power_profile, p.swappiness, p.thp, p.bbr
                ),
            );
        }
        ui.horizontal(|ui| {
            if ui.button(i18n::tr("Uygula")).clicked() {
                let name = self.selected_profile.clone();
                self.apply_profile(&name);
            }
            if ui.button(i18n::tr("Sil")).clicked() && !self.selected_profile.is_empty() {
                self.profiles.remove(&self.selected_profile);
                let _ = profiles::save_all(&self.profiles);
                self.selected_profile.clear();
            }
        });

        ui.add_space(10.0);
        theme::subheading(ui, &i18n::tr("Anlık Görüntü (Snapshot) & Geri Yükle"));
        ui.horizontal(|ui| {
            ui.label(i18n::tr("İsim:"));
            ui.text_edit_singleline(&mut self.snapshot_name);
            if ui.button(i18n::tr("Snapshot Al")).clicked() {
                match snapshot::capture(&self.snapshot_name) {
                    Ok(s) => {
                        self.status_msg = format!("{}: {}", i18n::tr("Snapshot alındı"), s.name);
                        self.snapshot_name.clear();
                        self.refresh_snapshots();
                        history::record("Snapshot", &s.name, true);
                    }
                    Err(e) => self.status_msg = e,
                }
            }
            if ui.button(i18n::tr("Otomatik Snapshot")).clicked() {
                match snapshot::capture_auto("Arayüz") {
                    Ok(s) => {
                        self.status_msg =
                            i18n::tr_with("✓ Otomatik snapshot: {name}", &[("name", &s.name)]);
                        self.refresh_snapshots();
                    }
                    Err(e) => self.status_msg = format!("✗ {}", e),
                }
            }
            if ui.button(i18n::tr("Listeyi Yenile")).clicked() {
                self.refresh_snapshots();
            }
        });

        if let Some(op) = snapshot::get_last_operation() {
            theme::card(ui, |ui| {
                let ts = chrono::DateTime::<chrono::Local>::from(
                    std::time::UNIX_EPOCH + std::time::Duration::from_secs_f64(op.ts.max(0.0)),
                );
                ui.horizontal_wrapped(|ui| {
                    theme::warn(
                        ui,
                        &i18n::tr_with(
                            "Son işlem: {desc} ({time})",
                            &[
                                ("desc", &op.description),
                                ("time", &ts.format("%Y-%m-%d %H:%M").to_string()),
                            ],
                        ),
                    );
                    if ui.button(i18n::tr("↶ Son işlemi geri al")).clicked() {
                        self.undo_last_operation();
                    }
                    if ui.button(i18n::tr("Farkı gör")).clicked() {
                        if let Some(snap) = snapshot::load(&op.snapshot) {
                            let st = gameopt::read_status();
                            let items = snapshot::diff_from_status(&snap, &st);
                            self.snapshot_diff = if items.is_empty() {
                                i18n::tr("Fark yok (sistem snapshot ile aynı).")
                            } else {
                                snapshot::format_diff(&items)
                            };
                        }
                    }
                    if ui.button(i18n::tr("Kaydı temizle")).clicked() {
                        snapshot::clear_last_operation();
                    }
                });
            });
        }

        ui.add_space(4.0);
        ui.label(i18n::tr("Geri yüklenecek kategoriler:"));
        ui.horizontal_wrapped(|ui| {
            for cat in snapshot::RESTORE_CATEGORIES {
                let entry = self
                    .snapshot_categories
                    .entry(cat.to_string())
                    .or_insert(true);
                ui.checkbox(entry, *cat);
            }
        });

        let snaps = self.snapshots.clone();
        if snaps.is_empty() {
            theme::muted(ui, &i18n::tr("Snapshot yok."));
        }
        for s in &snaps {
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut self.selected_snapshot, s.name.clone(), &s.name);
                let ts = chrono::DateTime::<chrono::Local>::from(
                    std::time::UNIX_EPOCH
                        + std::time::Duration::from_secs_f64(s.created_at.max(0.0)),
                );
                theme::muted(ui, ts.format("%Y-%m-%d %H:%M").to_string().as_str());
                if ui.button(i18n::tr("İncele")).clicked() {
                    self.snapshot_preview = snapshot::format_snapshot(s);
                }
                if ui.button(i18n::tr("Fark")).clicked() {
                    let st = gameopt::read_status();
                    let items = snapshot::diff_from_status(s, &st);
                    self.snapshot_diff = if items.is_empty() {
                        i18n::tr("Fark yok (sistem snapshot ile aynı).")
                    } else {
                        snapshot::format_diff(&items)
                    };
                }
                if ui.button(i18n::tr("Geri Yükle")).clicked() {
                    self.selected_snapshot = s.name.clone();
                    self.restore_selected_snapshot(false);
                }
                if ui.button(i18n::tr("Tümünü Geri Yükle")).clicked() {
                    self.selected_snapshot = s.name.clone();
                    self.restore_selected_snapshot(true);
                }
                if ui.button(i18n::tr("Sil")).clicked() {
                    match snapshot::delete_snapshot(&s.name) {
                        Ok(()) => {
                            self.status_msg =
                                i18n::tr_with("Snapshot silindi: {name}", &[("name", &s.name)]);
                            self.refresh_snapshots();
                        }
                        Err(e) => self.status_msg = format!("✗ {}", e),
                    }
                }
            });
        }
        if !self.snapshot_preview.is_empty() {
            ui.add_space(6.0);
            theme::subheading(ui, &i18n::tr("Snapshot Özeti"));
            let mut text = self.snapshot_preview.clone();
            ui.add(
                egui::TextEdit::multiline(&mut text)
                    .desired_rows(8)
                    .font(egui::TextStyle::Monospace)
                    .desired_width(f32::INFINITY),
            );
        }
        if !self.snapshot_diff.is_empty() {
            ui.add_space(6.0);
            theme::subheading(ui, &i18n::tr("Önce / Sonra Farkı"));
            let mut text = self.snapshot_diff.clone();
            ui.add(
                egui::TextEdit::multiline(&mut text)
                    .desired_rows(5)
                    .font(egui::TextStyle::Monospace)
                    .desired_width(f32::INFINITY),
            );
        }
    }

    fn ui_games(&mut self, ui: &mut egui::Ui) {
        theme::heading(ui, &i18n::tr("Oyunlar"));
        ui.horizontal_wrapped(|ui| {
            if ui.button(i18n::tr("Kütüphaneyi yenile")).clicked() {
                self.refresh_games();
            }
            ui.label(i18n::tr("Ara..."));
            ui.add(egui::TextEdit::singleline(&mut self.games_query).desired_width(180.0));
            ui.separator();
            ui.label(i18n::tr("Mod:"));
            egui::ComboBox::from_id_source("game_mode_filter")
                .selected_text(i18n::tr(games::mode_label(&self.games_mode_filter)))
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_label(self.games_mode_filter == "all", "Tümü")
                        .clicked()
                    {
                        self.games_mode_filter = "all".into();
                    }
                    for (k, label) in games::MODE_LABELS {
                        if ui
                            .selectable_label(self.games_mode_filter == *k, i18n::tr(label))
                            .clicked()
                        {
                            self.games_mode_filter = k.to_string();
                        }
                    }
                });
            ui.label(i18n::tr("VRAM:"));
            egui::ComboBox::from_id_source("game_tier_filter")
                .selected_text(i18n::tr(games::tier_label(&self.games_tier_filter)))
                .show_ui(ui, |ui| {
                    for (k, label) in games::TIER_LABELS {
                        if ui
                            .selectable_label(self.games_tier_filter == *k, i18n::tr(label))
                            .clicked()
                        {
                            self.games_tier_filter = k.to_string();
                        }
                    }
                });
        });
        ui.separator();

        let filtered: Vec<&'static games::GameProfile> = games::search(&self.games_query)
            .into_iter()
            .filter(|g| {
                let mode_ok = self.games_mode_filter == "all"
                    || g.mode == self.games_mode_filter
                    || g.mode == "either";
                let tier_ok = self.games_tier_filter == "all"
                    || g.graphics.iter().any(|s| s.tier == self.games_tier_filter);
                mode_ok && tier_ok
            })
            .collect();

        ui.horizontal_top(|ui| {
            // Sol: katalog listesi
            ui.allocate_ui_with_layout(
                egui::vec2(300.0, 0.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_min_width(280.0);
                    ui.set_max_width(300.0);
                    theme::subheading(ui, &format!("Katalog ({})", filtered.len()));
                    egui::ScrollArea::vertical()
                        .id_source("game_catalog_scroll")
                        .max_height(520.0)
                        .show(ui, |ui| {
                            let mut pick: Option<String> = None;
                            for g in &filtered {
                                let installed = self.is_steam_installed(g.steam_appid);
                                let label = if installed {
                                    format!("{}  ● kurulu", g.name)
                                } else {
                                    g.name.clone()
                                };
                                if ui
                                    .selectable_label(self.games_selected_id == g.id, label)
                                    .clicked()
                                {
                                    pick = Some(g.id.clone());
                                }
                                ui.horizontal(|ui| {
                                    theme::muted(
                                        ui,
                                        &format!(
                                            "{} • {} • {}",
                                            g.steam_appid,
                                            games::mode_label(&g.mode),
                                            g.tags.join(", ")
                                        ),
                                    );
                                });
                            }
                            if let Some(id) = pick {
                                self.select_game(&id);
                            }
                        });
                },
            );

            ui.separator();

            // Sağ: seçili oyun detayı
            ui.vertical(|ui| {
                let Some(game) = games::by_id(&self.games_selected_id) else {
                    theme::muted(ui, &i18n::tr("Bir oyun seçin."));
                    return;
                };
                let installed = self.is_steam_installed(game.steam_appid);
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        egui::RichText::new(&game.name)
                            .size(18.0)
                            .strong()
                            .color(theme::ACCENT),
                    );
                    ui.label(format!(
                        "AppID {} • {}",
                        game.steam_appid,
                        i18n::tr(game.mode_label())
                    ));
                    if installed {
                        theme::ok(ui, &i18n::tr("● Steam'de kurulu"));
                        if ui.button(i18n::tr("Steam'de Aç")).clicked() {
                            if let Err(e) = std::process::Command::new("xdg-open")
                                .arg(games::cache::steam_run_url(game.steam_appid))
                                .spawn()
                            {
                                self.status_msg = i18n::tr_with(
                                    "✗ Steam açılamadı: {e}",
                                    &[("e", &e.to_string())],
                                );
                            }
                        }
                    } else {
                        theme::muted(ui, &i18n::tr("○ Steam'de kurulu değil"));
                    }
                });
                ui.label(&game.summary);
                if !game.tags.is_empty() {
                    theme::muted(
                        ui,
                        &i18n::tr_with("Etiketler: {tags}", &[("tags", &game.tags.join(", "))]),
                    );
                }

                ui.add_space(8.0);
                theme::card(ui, |ui| {
                    theme::subheading(ui, &i18n::tr("Başlatma Seçeneği Oluşturucu"));
                    ui.horizontal_wrapped(|ui| {
                        for w in [
                            "prime-run",
                            "game-performance",
                            "gamemoderun",
                            "mangohud",
                            "gamescope",
                        ] {
                            let mut on = self.game_launch_cfg.wrappers.iter().any(|x| x == w);
                            if ui.checkbox(&mut on, w).changed() {
                                if on {
                                    self.game_launch_cfg.wrappers.push(w.to_string());
                                } else {
                                    self.game_launch_cfg.wrappers.retain(|x| x != w);
                                }
                            }
                        }
                        ui.checkbox(
                            &mut self.game_launch_cfg.abrek_wrap,
                            "abrek-optimizer --game",
                        );
                    });
                    ui.horizontal(|ui| {
                        ui.label(i18n::tr("Gamescope argümanları:"));
                        ui.add(
                            egui::TextEdit::singleline(&mut self.game_gamescope_args_text)
                                .desired_width(220.0),
                        );
                        ui.label(i18n::tr("Oyun argümanları:"));
                        ui.add(
                            egui::TextEdit::singleline(&mut self.game_args_text)
                                .desired_width(220.0),
                        );
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.label(i18n::tr("Ortam:"));
                        ui.add(
                            egui::TextEdit::singleline(&mut self.game_env_key)
                                .hint_text(i18n::tr("DEĞİŞKEN"))
                                .desired_width(130.0),
                        );
                        ui.add(
                            egui::TextEdit::singleline(&mut self.game_env_val)
                                .hint_text(i18n::tr("değer"))
                                .desired_width(130.0),
                        );
                        if ui.button(i18n::tr("Ekle")).clicked() {
                            let k = self.game_env_key.trim().to_string();
                            let v = self.game_env_val.trim().to_string();
                            if !k.is_empty() {
                                self.game_launch_cfg.env.push((k, v));
                                self.game_env_key.clear();
                                self.game_env_val.clear();
                            }
                        }
                    });
                    let mut remove_idx: Option<usize> = None;
                    ui.horizontal_wrapped(|ui| {
                        for (i, (k, v)) in self.game_launch_cfg.env.iter().enumerate() {
                            if ui.button(format!("{}={} ✕", k, v)).clicked() {
                                remove_idx = Some(i);
                            }
                        }
                    });
                    if let Some(i) = remove_idx {
                        self.game_launch_cfg.env.remove(i);
                    }
                    // Metin alanlarını cfg'ye yansıt
                    self.game_launch_cfg.gamescope_args = self
                        .game_gamescope_args_text
                        .split_whitespace()
                        .map(|s| s.to_string())
                        .collect();
                    self.game_launch_cfg.game_args = self
                        .game_args_text
                        .split_whitespace()
                        .map(|s| s.to_string())
                        .collect();
                    let built = games::launch::build_launch_options(
                        &self.game_launch_cfg,
                        Some(game.steam_appid),
                    );
                    match &built {
                        Ok(opts) => {
                            ui.horizontal(|ui| {
                                ui.label(i18n::tr("Sonuç:"));
                                let mut text = opts.clone();
                                ui.add(
                                    egui::TextEdit::singleline(&mut text)
                                        .desired_width(480.0)
                                        .font(egui::TextStyle::Monospace),
                                );
                                if ui.button(i18n::tr("Kopyala")).clicked() {
                                    ui.output_mut(|o| o.copied_text = opts.clone());
                                    self.status_msg = i18n::tr("Kopyalandı ✓");
                                }
                            });
                        }
                        Err(e) => theme::err(ui, &format!("✗ {}", e)),
                    }
                    if !game.launch_presets.is_empty() {
                        ui.add_space(4.0);
                        ui.label(i18n::tr("Hazır seçenekler:"));
                        for preset in &game.launch_presets {
                            ui.horizontal_wrapped(|ui| {
                                if ui
                                    .button(i18n::tr_with(
                                        "{label} kopyala",
                                        &[("label", &preset.label)],
                                    ))
                                    .clicked()
                                {
                                    ui.output_mut(|o| o.copied_text = preset.options.clone());
                                    self.game_custom_launch = preset.options.clone();
                                    self.status_msg = i18n::tr("Kopyalandı ✓");
                                }
                                theme::muted(
                                    ui,
                                    &format!("{} — {}", preset.description, preset.options),
                                );
                            });
                        }
                    }
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label(i18n::tr("Özel seçenekleri doğrula:"));
                        ui.add(
                            egui::TextEdit::singleline(&mut self.game_custom_launch)
                                .desired_width(420.0)
                                .hint_text("%command% ..."),
                        );
                        if ui.button(i18n::tr("Doğrula")).clicked() {
                            let issues = games::launch::validate_launch(&self.game_custom_launch);
                            self.game_validate_msg = if issues.is_empty() {
                                i18n::tr("✓ Geçerli başlatma seçeneği.")
                            } else {
                                issues.join("\n")
                            };
                        }
                    });
                    if !self.game_validate_msg.is_empty() {
                        if self.game_validate_msg.starts_with('✓') {
                            theme::ok(ui, &self.game_validate_msg);
                        } else {
                            theme::err(ui, &self.game_validate_msg);
                        }
                    }
                });

                ui.add_space(8.0);
                theme::card(ui, |ui| {
                    theme::subheading(ui, &i18n::tr("Tweak'ler"));
                    let st_opt = self.game_status.clone();
                    let tweaks = games::tweaks_for_game(game, st_opt.as_ref());
                    if let Some(st) = &st_opt {
                        let (ok_n, need_n, manual_n) = games::summarize(&tweaks, st);
                        ui.label(i18n::tr_with(
                            "{ok} tamam • {need} uygulanmalı • {manual} manuel",
                            &[
                                ("ok", &ok_n.to_string()),
                                ("need", &need_n.to_string()),
                                ("manual", &manual_n.to_string()),
                            ],
                        ));
                    }
                    let mut apply_clicked = false;
                    for tw in &tweaks {
                        let state = st_opt.as_ref().map(|st| tw.state(st)).unwrap_or("?");
                        ui.horizontal_wrapped(|ui| {
                            let (color, mark) = match state {
                                games::STATE_OK => (theme::SUCCESS, "✓"),
                                games::STATE_NEEDED => (theme::WARNING, "!"),
                                games::STATE_MANUAL => (theme::INFO, "i"),
                                _ => (theme::MUTED, "-"),
                            };
                            ui.colored_label(color, format!("[{}] {} ({})", mark, tw.title, state));
                            theme::muted(ui, tw.description);
                        });
                    }
                    if ui.button(i18n::tr("Eksik tweak'leri uygula")).clicked() {
                        apply_clicked = true;
                    }
                    if apply_clicked {
                        self.apply_game_tweaks((*game).clone());
                    }
                });

                ui.add_space(8.0);
                theme::card(ui, |ui| {
                    theme::subheading(ui, &i18n::tr("Grafik Ayarları"));
                    egui::Grid::new(format!("graphics_{}", game.id))
                        .striped(true)
                        .show(ui, |ui| {
                            ui.strong(i18n::tr("Ayar"));
                            ui.strong(i18n::tr("Öneri"));
                            ui.strong(i18n::tr("Neden"));
                            ui.strong(i18n::tr("VRAM"));
                            ui.end_row();
                            for s in &game.graphics {
                                if self.games_tier_filter != "all"
                                    && s.tier != "all"
                                    && s.tier != self.games_tier_filter
                                {
                                    continue;
                                }
                                ui.label(&s.setting);
                                ui.label(&s.value);
                                ui.label(&s.why);
                                ui.label(i18n::tr(games::tier_label(&s.tier)));
                                ui.end_row();
                            }
                        });
                });

                if !game.tips.is_empty() {
                    ui.add_space(6.0);
                    theme::card(ui, |ui| {
                        theme::subheading(ui, &i18n::tr("İpuçları"));
                        for t in &game.tips {
                            ui.label(format!("• {}", t));
                        }
                    });
                }
                if !game.known_issues.is_empty() {
                    ui.add_space(6.0);
                    theme::card(ui, |ui| {
                        theme::subheading(ui, &i18n::tr("Bilinen Sorunlar"));
                        for t in &game.known_issues {
                            theme::warn(ui, &format!("! {}", t));
                        }
                    });
                }
                if !game.proton_notes.is_empty() {
                    ui.add_space(6.0);
                    theme::card(ui, |ui| {
                        theme::subheading(ui, &i18n::tr("Proton Notları"));
                        ui.label(&game.proton_notes);
                    });
                }
                if !game.sources.is_empty() {
                    ui.add_space(6.0);
                    theme::subheading(ui, &i18n::tr("Kaynaklar"));
                    for (title, url) in &game.sources {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(format!("{}:", title));
                            ui.hyperlink_to(url, url);
                        });
                    }
                }

                ui.add_space(10.0);
                theme::card(ui, |ui| {
                    theme::subheading(ui, &i18n::tr("Shader Cache"));
                    let vendor = self
                        .game_status
                        .as_ref()
                        .map(|s| s.gpu_vendor.clone())
                        .unwrap_or_default();
                    ui.horizontal_wrapped(|ui| {
                        ui.label(i18n::tr_with(
                            "Boyut: {size}",
                            &[("size", &cleaner::human_size(self.game_shader_size))],
                        ));
                        if ui.button(i18n::tr("Yeniden hesapla")).clicked() {
                            self.game_shader_size = games::cache::shader_cache_size(game);
                        }
                        if ui.button(i18n::tr("Shader cache temizle")).clicked() {
                            let (freed, errs) = games::cache::clean_shader_cache(game);
                            self.game_shader_size = games::cache::shader_cache_size(game);
                            history::record("Shader cache temizle", &game.name, errs.is_empty());
                            self.status_msg = if errs.is_empty() {
                                i18n::tr_with(
                                    "✓ {size} boşaltıldı",
                                    &[("size", &cleaner::human_size(freed))],
                                )
                            } else {
                                format!("✗ {}", errs.join("; "))
                            };
                        }
                        if !vendor.is_empty() {
                            let has_env = games::cache::has_shader_cache_env(&vendor);
                            if ui
                                .button(if has_env {
                                    i18n::tr("Shader cache ortamı kurulu ✓")
                                } else {
                                    i18n::tr("Shader cache ortamını uygula")
                                })
                                .clicked()
                            {
                                let cmd = games::cache::cmd_shader_cache_env(&vendor);
                                self.apply_raw_command(cmd, "Shader cache ortamı", &vendor);
                            }
                        }
                    });
                    theme::muted(
                        ui,
                        &i18n::tr_with(
                            "Ortam dosyası: {path}",
                            &[(
                                "path",
                                &games::cache::shader_env_file().display().to_string(),
                            )],
                        ),
                    );
                });
            });
        });
    }

    fn ui_history(&mut self, ui: &mut egui::Ui) {
        theme::heading(ui, &i18n::tr("Geçmiş"));
        if ui.button(i18n::tr("Yenile")).clicked() {
            self.refresh_history();
        }
        ui.separator();
        egui::ScrollArea::vertical()
            .max_height(560.0)
            .show(ui, |ui| {
                egui::Grid::new("hist").striped(true).show(ui, |ui| {
                    ui.strong(i18n::tr("Zaman"));
                    ui.strong(i18n::tr("İşlem"));
                    ui.strong(i18n::tr("Detay"));
                    ui.strong(i18n::tr("Durum"));
                    ui.end_row();
                    for e in &self.history_entries {
                        let ts = chrono::DateTime::<chrono::Local>::from(
                            std::time::UNIX_EPOCH + std::time::Duration::from_secs_f64(e.ts),
                        );
                        ui.label(ts.format("%Y-%m-%d %H:%M:%S").to_string());
                        ui.label(&e.action);
                        ui.label(&e.detail);
                        if e.ok {
                            theme::ok(ui, "✓");
                        } else {
                            theme::err(ui, "✗");
                        }
                        ui.end_row();
                    }
                });
            });
        if self.history_entries.is_empty() {
            theme::muted(ui, &i18n::tr("(kayıt yok)"));
        }
    }

    fn ui_report(&mut self, ui: &mut egui::Ui) {
        theme::heading(ui, &i18n::tr("Sistem Raporu"));
        ui.horizontal_wrapped(|ui| {
            if ui.button(i18n::tr("Denetle")).clicked() {
                self.doctor_report = Some(doctor::run_doctor());
                self.status_msg = i18n::tr("Doctor tamamlandı");
            }
            if ui.button(i18n::tr("Güncellemeleri denetle")).clicked() {
                self.start_update_check();
            }
            if ui.button(i18n::tr("Raporu yenile")).clicked() {
                self.refresh_health();
                self.refresh_game_status();
            }
        });
        ui.separator();

        // --- Doctor ---
        if let Some(rep) = self.doctor_report.clone() {
            let mut json = rep.to_json();
            ui.label(
                egui::RichText::new(format!(
                    "✓ {}  ! {}  ✗ {}  i {}",
                    rep.ok_count(),
                    rep.warn_count(),
                    rep.error_count(),
                    rep.info_count()
                ))
                .strong(),
            );
            ui.add_space(6.0);
            for c in &rep.checks {
                match c.status.as_str() {
                    "ok" => theme::ok(ui, &format!("✓ {} — {}", c.title, c.detail)),
                    "warn" => theme::warn(ui, &format!("! {} — {}", c.title, c.detail)),
                    "error" => theme::err(ui, &format!("✗ {} — {}", c.title, c.detail)),
                    _ => theme::muted(ui, &format!("i {} — {}", c.title, c.detail)),
                }
                if !c.hint.is_empty() {
                    theme::muted(ui, &format!("    → {}", c.hint));
                }
            }
            ui.horizontal(|ui| {
                ui.label(i18n::tr("JSON:"));
                if ui.button(i18n::tr("JSON kopyala")).clicked() {
                    ui.output_mut(|o| o.copied_text = json.clone());
                    self.status_msg = i18n::tr("Kopyalandı ✓");
                }
            });
            ui.add(
                egui::TextEdit::multiline(&mut json)
                    .desired_rows(8)
                    .font(egui::TextStyle::Monospace)
                    .desired_width(f32::INFINITY),
            );
        } else {
            theme::muted(ui, &i18n::tr("Henüz denetim çalıştırılmadı."));
        }

        ui.add_space(12.0);
        ui.separator();
        theme::subheading(ui, &i18n::tr("Sağlık Trendi"));
        let samples = trend::samples(30);
        if samples.is_empty() {
            theme::muted(ui, &i18n::tr("Henüz trend örneği yok."));
        } else {
            let (rect, _) = ui.allocate_exact_size(
                egui::vec2(ui.available_width().min(620.0), 80.0),
                egui::Sense::hover(),
            );
            let painter = ui.painter();
            painter.rect_filled(rect, 2.0, theme::EXTREME);
            let n = samples.len().max(1) as f32;
            let w = rect.width() / n;
            for (i, s) in samples.iter().enumerate() {
                let frac = (s.score.clamp(0, 100) as f32) / 100.0;
                let h = rect.height() * frac;
                let x = rect.left() + i as f32 * w;
                let bar = egui::Rect::from_min_max(
                    egui::pos2(x + 1.0, rect.bottom() - h),
                    egui::pos2(x + w - 1.0, rect.bottom()),
                );
                let color = if s.score >= 80 {
                    theme::SUCCESS
                } else if s.score >= 50 {
                    theme::WARNING
                } else {
                    theme::DANGER
                };
                painter.rect_filled(bar, 1.0, color);
            }
            if let Some(last) = samples.last() {
                theme::muted(
                    ui,
                    &i18n::tr_with(
                        "Son skor: {score} • {n} örnek (saatlik kayıt)",
                        &[
                            ("score", &last.score.to_string()),
                            ("n", &samples.len().to_string()),
                        ],
                    ),
                );
            }
        }

        ui.add_space(12.0);
        ui.separator();
        theme::subheading(ui, &i18n::tr("FPS Logları (MangoHud)"));
        ui.horizontal_wrapped(|ui| {
            if ui.button(i18n::tr("Logları tara")).clicked() {
                self.scan_fps_logs();
            }
            if !self.fps_scanned {
                self.scan_fps_logs();
            }
            if ui.button(i18n::tr("Karşılaştır")).clicked() {
                match (&self.fps_before, &self.fps_after) {
                    (Some(b), Some(a)) => match fpslog::compare(b, a) {
                        Ok(cmp) => {
                            self.fps_comparison_text = fpslog::format_comparison(&cmp);
                            history::record(
                                "FPS karşılaştırma",
                                &format!("{} → {}", b.source, a.source),
                                true,
                            );
                        }
                        Err(e) => self.fps_msg = format!("✗ {}", e),
                    },
                    _ => self.fps_msg = i18n::tr("Önce ve sonra logu seçin."),
                }
            }
        });
        if !self.fps_msg.is_empty() {
            ui.label(&self.fps_msg);
        }
        let logs = self.fps_logs.clone();
        if logs.is_empty() {
            theme::muted(
                ui,
                &i18n::tr("MangoHud CSV logu bulunamadı (MANGOHUD_LOG_DIR veya ~/MangoHud)."),
            );
        } else {
            egui::ScrollArea::vertical()
                .id_source("fps_logs_scroll")
                .max_height(160.0)
                .show(ui, |ui| {
                    for p in &logs {
                        let mtime = std::fs::metadata(p)
                            .and_then(|m| m.modified())
                            .ok()
                            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                            .map(|d| d.as_secs_f64())
                            .unwrap_or(0.0);
                        ui.horizontal_wrapped(|ui| {
                            let name = p
                                .file_name()
                                .map(|n| n.to_string_lossy().to_string())
                                .unwrap_or_else(|| p.to_string_lossy().to_string());
                            ui.label(format!("{} ({})", name, fpslog::format_log_time(mtime)));
                            if ui.button(i18n::tr("Önce olarak yükle")).clicked() {
                                self.load_fps_log(p, false);
                            }
                            if ui.button(i18n::tr("Sonra olarak yükle")).clicked() {
                                self.load_fps_log(p, true);
                            }
                        });
                    }
                });
        }
        if let Some(st) = &self.fps_before {
            theme::card(ui, |ui| {
                ui.label(i18n::tr_with("Önce: {source}", &[("source", &st.source)]));
                ui.label(fpslog::format_stats(st));
                if !st.has_data() {
                    theme::muted(ui, &i18n::tr("Veri yok."));
                }
            });
        }
        if let Some(st) = &self.fps_after {
            theme::card(ui, |ui| {
                ui.label(i18n::tr_with("Sonra: {source}", &[("source", &st.source)]));
                ui.label(fpslog::format_stats(st));
                if let Some(g) = st.gpu_load {
                    theme::muted(
                        ui,
                        &i18n::tr_with("GPU yükü: {pct}%", &[("pct", &format!("{g:.0}"))]),
                    );
                }
                if let Some(c) = st.cpu_load {
                    theme::muted(
                        ui,
                        &i18n::tr_with("CPU yükü: {pct}%", &[("pct", &format!("{c:.0}"))]),
                    );
                }
            });
        }
        if !self.fps_comparison_text.is_empty() {
            theme::card(ui, |ui| {
                let mut text = self.fps_comparison_text.clone();
                ui.add(
                    egui::TextEdit::multiline(&mut text)
                        .desired_rows(4)
                        .font(egui::TextStyle::Monospace)
                        .desired_width(f32::INFINITY),
                );
            });
        }

        ui.add_space(12.0);
        ui.separator();
        theme::subheading(ui, &i18n::tr("Güncellemeler"));
        let mut enabled = self.update_enabled;
        if ui
            .checkbox(
                &mut enabled,
                i18n::tr(
                    "Otomatik güncelleme denetimini etkinleştir (günde en fazla 1 kez, GitHub API)",
                ),
            )
            .changed()
        {
            update::set_update_check_enabled(enabled);
            self.update_enabled = enabled;
        }
        if !self.update_msg.is_empty() {
            ui.label(&self.update_msg);
        }
        if self.update_rx.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(i18n::tr("Güncelleme denetleniyor..."));
            });
        }
        if let Some(info) = &self.update_cached {
            theme::card(ui, |ui| {
                ui.label(
                    egui::RichText::new(i18n::tr_with(
                        "Yeni sürüm: {version} ({tag})",
                        &[("version", &info.version), ("tag", &info.tag)],
                    ))
                    .strong(),
                );
                if !info.name.is_empty() {
                    ui.label(&info.name);
                }
                ui.horizontal(|ui| {
                    if ui.button(i18n::tr("Bağlantıyı kopyala")).clicked() {
                        ui.output_mut(|o| o.copied_text = info.url.clone());
                        self.status_msg = i18n::tr("Kopyalandı ✓");
                    }
                    ui.hyperlink_to(&info.url, &info.url);
                });
                if !info.notes.is_empty() {
                    let mut notes = info.notes.clone();
                    ui.add(
                        egui::TextEdit::multiline(&mut notes)
                            .desired_rows(4)
                            .desired_width(f32::INFINITY),
                    );
                }
            });
        }

        ui.add_space(12.0);
        ui.separator();
        theme::subheading(ui, &i18n::tr("Ayarlar"));
        ui.horizontal(|ui| {
            ui.label(i18n::tr("Dil"));
            if ui.button("Türkçe").clicked() {
                i18n::save("tr");
            }
            if ui.button("English").clicked() {
                i18n::save("en");
            }
        });
        let mut autostart_on = app_autostart_enabled();
        if ui
            .checkbox(
                &mut autostart_on,
                i18n::tr("Oturum açılışında Abrek Optimizer'ı başlat"),
            )
            .changed()
        {
            match set_app_autostart(autostart_on) {
                Ok(()) => {
                    history::record("Autostart", "abrek-optimizer", true);
                    self.status_msg = if autostart_on {
                        i18n::tr("✓ Otomatik başlatma etkin")
                    } else {
                        i18n::tr("✓ Otomatik başlatma kapatıldı")
                    };
                }
                Err(e) => self.status_msg = format!("✗ {}", e),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::{EnvGuard, TEST_ENV_LOCK};
    use std::time::{Duration, Instant};

    fn test_app() -> App {
        let targets = cleaner::default_targets();
        let n = targets.len();
        App {
            tab: Tab::Overview,
            game_subtab: GameSubTab::Recommendations,
            status_msg: String::new(),
            show_about: false,
            show_search: false,
            search_q: String::new(),
            last_snapshot: perfmon::Snapshot::default(),
            health_score: 0,
            recs_overview: Vec::new(),
            trend_samples: Vec::new(),
            pkgmgr: None,
            packages: Vec::new(),
            pkg_filter: String::new(),
            pkg_selected: BTreeMap::new(),
            pkg_status: String::new(),
            pkg_purge: true,
            pkg_cascade: false,
            pkg_dep_info: String::new(),
            targets,
            target_checked: vec![false; n],
            target_sizes: vec![0; n],
            clean_status: String::new(),
            xdg_entries: Vec::new(),
            systemd_entries: Vec::new(),
            show_systemd: false,
            perf: perfmon::Snapshot::default(),
            procs: Vec::new(),
            proc_filter: String::new(),
            game_status: None,
            recs: Vec::new(),
            game_status_text: String::new(),
            profile_name: String::new(),
            profiles: BTreeMap::new(),
            selected_profile: String::new(),
            snapshots: Vec::new(),
            snapshot_name: String::new(),
            selected_snapshot: String::new(),
            snapshot_categories: BTreeMap::new(),
            snapshot_preview: String::new(),
            snapshot_diff: String::new(),
            game_list: Vec::new(),
            games_query: String::new(),
            games_mode_filter: "all".to_string(),
            games_tier_filter: "all".to_string(),
            games_selected_id: String::new(),
            game_launch_cfg: games::LaunchConfig::default(),
            game_env_key: String::new(),
            game_env_val: String::new(),
            game_gamescope_args_text: "-f".to_string(),
            game_args_text: String::new(),
            game_custom_launch: String::new(),
            game_validate_msg: String::new(),
            game_shader_size: 0,
            history_entries: Vec::new(),
            doctor_report: None,
            update_msg: String::new(),
            update_enabled: false,
            update_cached: None,
            update_rx: None,
            bg: BackgroundJob::new(),
            fps_logs: Vec::new(),
            fps_scanned: false,
            fps_before_path: None,
            fps_after_path: None,
            fps_before: None,
            fps_after: None,
            fps_msg: String::new(),
            fps_comparison_text: String::new(),
            service_statuses: Vec::new(),
            service_checked: Vec::new(),
            discovery_report: None,
            discovery_json: false,
            oyunmodu_panels: OyunmoduPanels::new(),
        }
    }

    fn test_env(label: &str) -> (PathBuf, EnvGuard) {
        let dir = std::env::temp_dir().join(format!(
            "abrek-mainwin-{}-{}-{}",
            std::process::id(),
            label,
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let env = EnvGuard::set(&[
            (
                "ABREK_STATE_DIR",
                dir.join("state").to_string_lossy().to_string(),
            ),
            (
                "ABREK_CONFIG_DIR",
                dir.join("config").to_string_lossy().to_string(),
            ),
        ]);
        (dir, env)
    }

    #[test]
    fn bg_outcome_applies_status_sizes_services_and_history() {
        let _lock = TEST_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let (dir, env) = test_env("outcome");
        let mut app = test_app();
        app.pkg_selected.insert("paket".into(), true);
        app.status_msg = "eski".into();

        let n = app.targets.len();
        assert!(n > 0);
        let sizes: Vec<u64> = (0..n as u64).map(|i| i + 1).collect();
        let statuses = vec![services::ServiceStatus {
            def: services::ServiceDef {
                id: "cups".into(),
                name: "CUPS".into(),
                description: "test".into(),
                units: vec!["cups.service".into()],
            },
            active: false,
            enabled: false,
            available: true,
            detail: "test".into(),
        }];

        app.apply_bg_outcome(BgOutcome {
            status: Some("✓ bitti".into()),
            pkg_status: Some("3 paket".into()),
            pkg_dep_info: Some("bağımlılık".into()),
            clean_status: Some("temiz".into()),
            history: vec![("Test işlemi".into(), "detay".into(), true)],
            refresh_packages: true,
            clear_pkg_selected: true,
            refresh_snapshots: true,
            refresh_sizes: Some(sizes.clone()),
            service_statuses: Some(statuses),
            refresh_game_status: false,
        });

        assert_eq!(app.status_msg, "✓ bitti");
        assert_eq!(app.pkg_status, "3 paket");
        assert_eq!(app.pkg_dep_info, "bağımlılık");
        assert_eq!(app.clean_status, "temiz");
        assert_eq!(app.target_sizes, sizes);
        assert!(app.pkg_selected.is_empty());
        assert_eq!(app.service_statuses.len(), 1);
        assert_eq!(app.service_checked.len(), 1);
        let entries = history::entries(10);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].action, "Test işlemi");
        assert_eq!(entries[0].detail, "detay");
        assert!(entries[0].ok);

        // Yanlış uzunluktaki boyut listesi mevcut boyutları bozmamalı.
        app.apply_bg_outcome(BgOutcome {
            refresh_sizes: Some(vec![9, 9]),
            ..Default::default()
        });
        assert_eq!(app.target_sizes, sizes);
        drop(env);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bg_busy_rejects_second_job_and_poll_applies_result() {
        let _lock = TEST_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let (dir, env) = test_env("busy");
        let mut app = test_app();
        let (tx, rx) = mpsc::channel::<()>();
        app.start_bg("ilk", "ilk başladı", move || {
            let _ = rx.recv();
            BgOutcome {
                status: Some("✓ ilk bitti".into()),
                ..Default::default()
            }
        });
        assert!(app.bg.is_busy());
        assert_eq!(app.status_msg, "ilk başladı");

        app.start_bg("ikinci", "ikinci başladı", BgOutcome::default);
        assert_eq!(
            app.status_msg,
            i18n::tr("Arka plan işlemi sürüyor; tamamlanmasını bekleyin.")
        );
        assert_eq!(app.bg.label(), Some("ilk"));

        tx.send(()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            app.poll_bg();
            if !app.bg.is_busy() {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(!app.bg.is_busy());
        assert_eq!(app.status_msg, "✓ ilk bitti");
        drop(env);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
