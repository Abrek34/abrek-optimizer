//! Oyun Modu sekmesindeki `oyunmodu` 1., 2., 4., 5. ve 6. aşama panelleri.
//!
//! Paneller CLI ile aynı çekirdek API'leri kullanır:
//! - 1. aşama: MangoHud CSV analizi, turlu kıyaslama ve rapor (salt okunur/arşiv)
//! - 2. aşama: oturum listesi, geri alma planı ve onaylı root geri alma
//! - 4. aşama: salt okunur gözlem (arka plan iş parçacığı, isteğe bağlı arşiv)
//! - 5. aşama: CPU izolasyon planı ve `systemd-run --user --scope` ile çalıştırma
//! - 6. aşama: IRQ yönlendirme planı ve onaylı, oturum kayıtlı root uygulaması
//!
//! Kural: hiçbir kazanç ölçülmeden iddia edilmez; root işlemleri öncesinde plan
//! ve geri alma yolu gösterilir, kullanıcı açık onay kutusunu işaretlemeden
//! uygulanmaz. Ağır işler (rapor, gözlem, izole komut) arayüzü bloklamamak için
//! arka plan iş parçacıklarında çalışır; sonuçlar `poll` ile toplanır.

use eframe::egui;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::core::{history, privops};
use crate::i18n;
use crate::oyunmodu::bench::{
    self, ComparisonReport, LogStats, NewRound, Phase, RoundMeta, RunMeta,
};
use crate::oyunmodu::discover::SystemRoots;
use crate::oyunmodu::irqroute::{self, IrqPlan, IrqSelection};
use crate::oyunmodu::isolate::{self, CpuChoice, IsolationPlan};
use crate::oyunmodu::monitor::{self, Monitor, MonitorReport};
use crate::oyunmodu::session::{self, Session, SessionStatus};
use crate::oyunmodu::topology;
use crate::ui::theme;

#[derive(Clone, Copy, PartialEq, Eq)]
enum IrqMode {
    Gpu,
    Explicit,
}

enum BenchMsg {
    RoundStarted(Result<Box<RoundMeta>, String>),
    RunAdded(Result<Box<RunMeta>, String>),
    ReportReady(Result<Box<ComparisonReport>, String>),
    Analyzed(Result<Box<LogStats>, String>),
}

enum MonitorMsg {
    Progress {
        samples: usize,
        elapsed_s: f64,
    },
    Done {
        report: Box<MonitorReport>,
        archive: bool,
        cancelled: bool,
    },
}

pub struct OyunmoduPanels {
    // 1. aşama — kıyaslama
    bench_loaded: bool,
    rounds: Vec<RoundMeta>,
    selected_round: String,
    run_metas: Vec<RunMeta>,
    bench_rx: Option<mpsc::Receiver<BenchMsg>>,
    bench_busy: Option<&'static str>,
    bench_msg: String,
    nr_id: String,
    nr_game: String,
    nr_appid: String,
    nr_scene: String,
    nr_settings: String,
    nr_resolution: String,
    nr_versions: String,
    nr_log_interval: String,
    nr_log_duration: String,
    nr_warmup: String,
    nr_threshold: String,
    nr_notes: String,
    add_phase: Phase,
    add_log_path: String,
    add_msg: String,
    analyze_path: String,
    analyze_warmup: String,
    analyze_interval: String,
    analyze_msg: String,
    analyze_output: String,
    verify_round: String,
    report: Option<ComparisonReport>,
    report_json: bool,
    report_output: String,
    report_msg: String,

    // 2. aşama — oturumlar
    sessions_loaded: bool,
    sessions: Vec<Session>,
    selected_session: String,
    session_confirm: bool,
    session_msg: String,

    // 4. aşama — gözlem
    mon_interval_ms: String,
    mon_duration_s: String,
    mon_label: String,
    mon_archive: bool,
    mon_rx: Option<mpsc::Receiver<MonitorMsg>>,
    mon_cancel: Option<Arc<AtomicBool>>,
    mon_progress: Option<(usize, f64)>,
    mon_report: Option<MonitorReport>,
    mon_output: String,
    mon_json: bool,
    mon_msg: String,

    // 5. aşama — CPU izolasyonu
    iso_cpular: String,
    iso_command: String,
    iso_plan: Option<IsolationPlan>,
    iso_rx: Option<mpsc::Receiver<Result<i32, String>>>,
    iso_running: bool,
    iso_msg: String,
    iso_output: String,

    // 6. aşama — IRQ yönlendirme
    irq_target: String,
    irq_mode: IrqMode,
    irq_irqs: String,
    irq_allow_shared: bool,
    irq_plan: Option<IrqPlan>,
    irq_confirm: bool,
    irq_msg: String,
    irq_output: String,
}

impl Default for OyunmoduPanels {
    fn default() -> Self {
        Self::new()
    }
}

impl OyunmoduPanels {
    pub fn new() -> Self {
        Self {
            bench_loaded: false,
            rounds: Vec::new(),
            selected_round: String::new(),
            run_metas: Vec::new(),
            bench_rx: None,
            bench_busy: None,
            bench_msg: String::new(),
            nr_id: String::new(),
            nr_game: String::new(),
            nr_appid: String::new(),
            nr_scene: String::new(),
            nr_settings: String::new(),
            nr_resolution: String::new(),
            nr_versions: String::new(),
            nr_log_interval: "0.0".to_string(),
            nr_log_duration: String::new(),
            nr_warmup: "0.0".to_string(),
            nr_threshold: format!("{:.1}", bench::DEFAULT_MIN_EFFECT_PCT),
            nr_notes: String::new(),
            add_phase: Phase::Baseline,
            add_log_path: String::new(),
            add_msg: String::new(),
            analyze_path: String::new(),
            analyze_warmup: "0.0".to_string(),
            analyze_interval: "0.0".to_string(),
            analyze_msg: String::new(),
            analyze_output: String::new(),
            verify_round: String::new(),
            report: None,
            report_json: false,
            report_output: String::new(),
            report_msg: String::new(),
            sessions_loaded: false,
            sessions: Vec::new(),
            selected_session: String::new(),
            session_confirm: false,
            session_msg: String::new(),
            mon_interval_ms: monitor::DEFAULT_INTERVAL_MS.to_string(),
            mon_duration_s: format!("{:.0}", monitor::DEFAULT_DURATION_S),
            mon_label: String::new(),
            mon_archive: true,
            mon_rx: None,
            mon_cancel: None,
            mon_progress: None,
            mon_report: None,
            mon_output: String::new(),
            mon_json: false,
            mon_msg: String::new(),
            iso_cpular: String::new(),
            iso_command: String::new(),
            iso_plan: None,
            iso_rx: None,
            iso_running: false,
            iso_msg: String::new(),
            iso_output: String::new(),
            irq_target: String::new(),
            irq_mode: IrqMode::Gpu,
            irq_irqs: String::new(),
            irq_allow_shared: false,
            irq_plan: None,
            irq_confirm: false,
            irq_msg: String::new(),
            irq_output: String::new(),
        }
    }

    /// Arka plan işi sürüyorsa arayüzün daha sık yeniden çizilmesini sağlar.
    pub fn is_busy(&self) -> bool {
        self.bench_rx.is_some() || self.mon_rx.is_some() || self.iso_rx.is_some()
    }

    /// Arka plan iş parçacıklarından gelen sonuçları toplar.
    pub fn poll(&mut self, status: &mut String) {
        self.poll_bench(status);
        self.poll_monitor(status);
        self.poll_isolate(status);
    }

    // -----------------------------------------------------------------------
    // 1. aşama — kıyaslama
    // -----------------------------------------------------------------------

    fn refresh_rounds_data(&mut self) {
        match bench::list_rounds() {
            Ok(rounds) => {
                self.rounds = rounds;
                self.bench_loaded = true;
                if !self
                    .rounds
                    .iter()
                    .any(|r| r.round_id == self.selected_round)
                {
                    self.selected_round = self
                        .rounds
                        .first()
                        .map(|r| r.round_id.clone())
                        .unwrap_or_default();
                }
                if !self.verify_round.is_empty()
                    && (self.verify_round == self.selected_round
                        || !self.rounds.iter().any(|r| r.round_id == self.verify_round))
                {
                    self.verify_round.clear();
                }
                self.refresh_selected_runs();
            }
            Err(e) => self.bench_msg = format!("✗ {e}"),
        }
    }

    fn refresh_selected_runs(&mut self) {
        if self.selected_round.is_empty() {
            self.run_metas.clear();
            return;
        }
        match bench::load_run_metas(&self.selected_round) {
            Ok(metas) => self.run_metas = metas,
            Err(e) => {
                self.run_metas.clear();
                self.bench_msg = format!("✗ {e}");
            }
        }
    }

    fn select_round(&mut self, id: String) {
        self.selected_round = id;
        self.report = None;
        self.report_output.clear();
        self.report_msg.clear();
        self.verify_round.clear();
        self.refresh_selected_runs();
    }

    fn spawn_bench_job<F>(&mut self, label: &'static str, job: F)
    where
        F: FnOnce() -> BenchMsg + Send + 'static,
    {
        if self.bench_rx.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.bench_rx = Some(rx);
        self.bench_busy = Some(label);
        std::thread::spawn(move || {
            let _ = tx.send(job());
        });
    }

    fn poll_bench(&mut self, status: &mut String) {
        let mut msgs = Vec::new();
        let mut disconnected = false;
        if let Some(rx) = &self.bench_rx {
            loop {
                match rx.try_recv() {
                    Ok(m) => msgs.push(m),
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        disconnected = true;
                        break;
                    }
                }
            }
        }
        if msgs.is_empty() && !disconnected {
            return;
        }
        self.bench_rx = None;
        self.bench_busy = None;
        // Başarılı bir sonuçtan hemen sonra kanalın kapanması normaldir;
        // yalnızca hiç mesaj gelmeden kopan kanal hata sayılır.
        let had_msgs = !msgs.is_empty();
        for msg in msgs {
            self.handle_bench_msg(msg, status);
        }
        if disconnected && !had_msgs {
            self.bench_msg = "✗ Kıyaslama iş parçacığı sonuç göndermeden kapandı.".to_string();
            *status = self.bench_msg.clone();
        }
    }

    fn handle_bench_msg(&mut self, msg: BenchMsg, status: &mut String) {
        match msg {
            BenchMsg::RoundStarted(Ok(meta)) => {
                let id = meta.round_id.clone();
                self.bench_msg = format!("✓ Tur oluşturuldu: {id}");
                *status = self.bench_msg.clone();
                self.report = None;
                self.report_output.clear();
                self.report_msg.clear();
                self.verify_round.clear();
                self.selected_round = id;
                self.refresh_rounds_data();
            }
            BenchMsg::RoundStarted(Err(e)) => {
                self.bench_msg = format!("✗ {e}");
                *status = self.bench_msg.clone();
            }
            BenchMsg::RunAdded(Ok(meta)) => {
                let mut text = format!(
                    "✓ Koşu eklendi: {} (sıra {}, {} örnek)",
                    meta.run_id, meta.order_index, meta.samples
                );
                for w in &meta.warnings {
                    text.push_str(&format!("\n  - {w}"));
                }
                self.add_msg = text;
                *status = format!("Koşu eklendi: {} ({} örnek)", meta.run_id, meta.samples);
                self.report = None;
                self.report_output.clear();
                self.report_msg = i18n::tr("Tur değişti; raporu yeniden oluşturun.").to_string();
                self.refresh_selected_runs();
            }
            BenchMsg::RunAdded(Err(e)) => {
                self.add_msg = format!("✗ {e}");
                *status = self.add_msg.clone();
            }
            BenchMsg::ReportReady(Ok(report)) => {
                let decision = i18n::tr(report.final_decision.label_tr());
                self.report_msg = format!("✓ {}: {}", i18n::tr("Rapor hazır"), decision);
                *status = self.report_msg.clone();
                self.render_report_output(&report);
                self.report = Some(*report);
            }
            BenchMsg::ReportReady(Err(e)) => {
                self.report_msg = format!("✗ {e}");
                *status = self.report_msg.clone();
            }
            BenchMsg::Analyzed(Ok(stats)) => {
                self.analyze_output = bench::format_stats_text(&stats);
                self.analyze_msg = format!(
                    "✓ {}: {} {}",
                    i18n::tr("Analiz tamam"),
                    stats.samples,
                    i18n::tr("örnek")
                );
                *status = self.analyze_msg.clone();
            }
            BenchMsg::Analyzed(Err(e)) => {
                self.analyze_msg = format!("✗ {e}");
                *status = self.analyze_msg.clone();
            }
        }
    }

    fn render_report_output(&mut self, report: &ComparisonReport) {
        self.report_output = if self.report_json {
            report.to_json_pretty()
        } else {
            report.format_text()
        };
    }

    fn start_bench_round(&mut self, status: &mut String) {
        let extra_versions = match parse_version_lines(&self.nr_versions) {
            Ok(v) => v,
            Err(e) => {
                self.bench_msg = format!("✗ {e}");
                *status = self.bench_msg.clone();
                return;
            }
        };
        let appid = match parse_opt_u32(&self.nr_appid, "Steam AppID") {
            Ok(v) => v,
            Err(e) => {
                self.bench_msg = format!("✗ {e}");
                *status = self.bench_msg.clone();
                return;
            }
        };
        let log_interval_ms = match parse_f64_or(&self.nr_log_interval, 0.0, "Log aralığı (ms)")
        {
            Ok(v) => v,
            Err(e) => {
                self.bench_msg = format!("✗ {e}");
                *status = self.bench_msg.clone();
                return;
            }
        };
        let log_duration_s = match parse_opt_f64(&self.nr_log_duration, "Log süresi (s)") {
            Ok(v) => v,
            Err(e) => {
                self.bench_msg = format!("✗ {e}");
                *status = self.bench_msg.clone();
                return;
            }
        };
        let warmup_cut_s = match parse_f64_or(&self.nr_warmup, 0.0, "Isınma kesimi (s)") {
            Ok(v) => v,
            Err(e) => {
                self.bench_msg = format!("✗ {e}");
                *status = self.bench_msg.clone();
                return;
            }
        };
        let min_effect_pct = match parse_f64_or(
            &self.nr_threshold,
            bench::DEFAULT_MIN_EFFECT_PCT,
            "Anlamlılık eşiği (%)",
        ) {
            Ok(v) => v,
            Err(e) => {
                self.bench_msg = format!("✗ {e}");
                *status = self.bench_msg.clone();
                return;
            }
        };
        let new = NewRound {
            id: self.nr_id.trim().to_string(),
            game: self.nr_game.trim().to_string(),
            appid,
            scene: self.nr_scene.trim().to_string(),
            settings: self.nr_settings.trim().to_string(),
            resolution: non_empty(&self.nr_resolution),
            extra_versions,
            log_interval_ms,
            log_duration_s,
            warmup_cut_s,
            min_effect_pct,
            notes: non_empty(&self.nr_notes),
        };
        self.bench_msg.clear();
        self.spawn_bench_job("Tur başlatılıyor...", move || {
            BenchMsg::RoundStarted(
                bench::start_round(&new)
                    .map(Box::new)
                    .map_err(|e| e.to_string()),
            )
        });
    }

    fn start_bench_add_run(&mut self, status: &mut String) {
        if self.selected_round.is_empty() {
            self.add_msg = format!("✗ {}", i18n::tr("Önce bir tur seçin veya başlatın."));
            *status = self.add_msg.clone();
            return;
        }
        let raw = self.add_log_path.trim();
        if raw.is_empty() {
            self.add_msg = format!("✗ {}", i18n::tr("MangoHud CSV yolu gerekli."));
            *status = self.add_msg.clone();
            return;
        }
        let round_id = self.selected_round.clone();
        let phase = self.add_phase;
        let log = PathBuf::from(raw);
        self.add_msg.clear();
        self.spawn_bench_job("Koşu ekleniyor...", move || {
            BenchMsg::RunAdded(
                bench::add_run(&round_id, phase, &log)
                    .map(Box::new)
                    .map_err(|e| e.to_string()),
            )
        });
    }

    fn start_bench_report(&mut self, status: &mut String) {
        if self.selected_round.is_empty() {
            self.report_msg = format!("✗ {}", i18n::tr("Önce bir tur seçin."));
            *status = self.report_msg.clone();
            return;
        }
        let round_id = self.selected_round.clone();
        let verify = if self.verify_round.is_empty() || self.verify_round == round_id {
            None
        } else {
            Some(self.verify_round.clone())
        };
        self.report_msg.clear();
        self.spawn_bench_job("Rapor hesaplanıyor...", move || {
            BenchMsg::ReportReady(
                bench::build_report(&round_id, verify.as_deref())
                    .map(Box::new)
                    .map_err(|e| e.to_string()),
            )
        });
    }

    fn start_bench_analyze(&mut self, status: &mut String) {
        let raw = self.analyze_path.trim();
        if raw.is_empty() {
            self.analyze_msg = format!("✗ {}", i18n::tr("MangoHud CSV yolu gerekli."));
            *status = self.analyze_msg.clone();
            return;
        }
        let warmup = match parse_f64_or(&self.analyze_warmup, 0.0, "Isınma (s)") {
            Ok(v) => v,
            Err(e) => {
                self.analyze_msg = format!("✗ {e}");
                *status = self.analyze_msg.clone();
                return;
            }
        };
        let interval = match parse_f64_or(&self.analyze_interval, 0.0, "Log aralığı (ms)") {
            Ok(v) => v,
            Err(e) => {
                self.analyze_msg = format!("✗ {e}");
                *status = self.analyze_msg.clone();
                return;
            }
        };
        let log = PathBuf::from(raw);
        self.analyze_msg.clear();
        self.spawn_bench_job("Log analiz ediliyor...", move || {
            BenchMsg::Analyzed(
                bench::analyze_file(&log, warmup, interval)
                    .map(Box::new)
                    .map_err(|e| e.to_string()),
            )
        });
    }

    pub fn ui_benchmark(&mut self, ui: &mut egui::Ui, status: &mut String) {
        if !self.bench_loaded {
            self.refresh_rounds_data();
        }
        theme::card(ui, |ui| {
            theme::subheading(ui, &i18n::tr("Kıyaslama (1. aşama)"));
            theme::muted(
                ui,
                &i18n::tr(
                    "En az 7 dönüşümlü temel + 7 aday koşusu gerekir. Ön rapor kazanç iddiası değildir; nihai sonuç için aynı meta ile ayrı doğrulama turu şarttır. %0,1 low yalnızca bilgidir.",
                ),
            );
            let busy = self.bench_rx.is_some();
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(!busy, egui::Button::new(i18n::tr("Yenile")))
                    .clicked()
                {
                    self.refresh_rounds_data();
                    *status = i18n::tr("Tur listesi yenilendi");
                }
                if busy {
                    ui.spinner();
                    theme::muted(ui, &i18n::tr(self.bench_busy.unwrap_or("Çalışıyor...")));
                }
            });
            theme::muted(
                ui,
                &i18n::tr("Hiçbir sistem ayarı değiştirilmez; yalnızca log ve meta arşivlenir."),
            );
            show_msg(ui, &self.bench_msg);
        });
        ui.add_space(10.0);

        self.ui_bench_rounds(ui, status);
        ui.add_space(10.0);
        self.ui_bench_new_round(ui, status);
        ui.add_space(10.0);
        self.ui_bench_add_run(ui, status);
        ui.add_space(10.0);
        self.ui_bench_report(ui, status);
        ui.add_space(10.0);
        self.ui_bench_analyze(ui, status);
    }

    fn ui_bench_rounds(&mut self, ui: &mut egui::Ui, status: &mut String) {
        let rounds = self.rounds.clone();
        let before = self.selected_round.clone();
        let busy = self.bench_rx.is_some();
        theme::card(ui, |ui| {
            theme::subheading(ui, &i18n::tr("Turlar"));
            if rounds.is_empty() {
                theme::muted(
                    ui,
                    &i18n::tr("Kayıtlı tur yok. Aşağıdan yeni bir tur başlatın."),
                );
            } else {
                for r in &rounds {
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .add_enabled(
                                !busy,
                                egui::Button::new(r.round_id.clone()).fill(
                                    if self.selected_round == r.round_id {
                                        theme::ACCENT_DARK
                                    } else {
                                        theme::INPUT
                                    },
                                ),
                            )
                            .clicked()
                        {
                            self.selected_round = r.round_id.clone();
                        }
                        theme::muted(
                            ui,
                            &format!(
                                "{} · {} / {} · eşik {:.2}%",
                                r.game, r.scene, r.created_at, r.min_effect_pct
                            ),
                        );
                    });
                }
            }
            if self.selected_round != before {
                self.select_round(self.selected_round.clone());
            }
            let selected = self
                .rounds
                .iter()
                .find(|r| r.round_id == self.selected_round)
                .cloned();
            if let Some(meta) = selected {
                ui.separator();
                ui.label(
                    egui::RichText::new(format!(
                        "{} — {} / {}",
                        meta.round_id, meta.game, meta.scene
                    ))
                    .strong()
                    .color(theme::TEXT),
                );
                theme::muted(
                    ui,
                    &format!(
                        "Ayarlar: {} (sha256: {}) · Çözünürlük: {} · Log aralığı: {:.1} ms · Isınma: {:.1} s · Eşik: {:.2}%",
                        meta.settings,
                        meta.settings_hash,
                        meta.resolution.as_deref().unwrap_or("-"),
                        meta.mangohud_log_interval_ms,
                        meta.warmup_cut_s,
                        meta.min_effect_pct
                    ),
                );
                if let Some(dur) = meta.mangohud_log_duration_s {
                    theme::muted(ui, &format!("Log süresi: {:.1} s", dur));
                }
                let versions = meta
                    .versions
                    .iter()
                    .map(|(k, v)| format!("{k}={v}"))
                    .collect::<Vec<_>>()
                    .join(", ");
                if !versions.is_empty() {
                    theme::muted(ui, &format!("Sürümler: {versions}"));
                }
                if let Some(n) = &meta.notes {
                    theme::muted(ui, &format!("Not: {n}"));
                }
                ui.add_space(4.0);
                let runs = self.run_metas.clone();
                if runs.is_empty() {
                    theme::muted(ui, &i18n::tr("Bu turda henüz koşu yok."));
                } else {
                    egui::Grid::new("om_bench_runs")
                        .num_columns(4)
                        .striped(true)
                        .spacing([16.0, 4.0])
                        .show(ui, |ui| {
                            ui.label(egui::RichText::new(i18n::tr("Koşu")).strong());
                            ui.label(egui::RichText::new(i18n::tr("Faz")).strong());
                            ui.label(egui::RichText::new(i18n::tr("Örnek")).strong());
                            ui.label(egui::RichText::new(i18n::tr("Uyarılar")).strong());
                            ui.end_row();
                            for run in &runs {
                                ui.label(&run.run_id);
                                ui.label(i18n::tr(run.phase.label_tr()));
                                ui.label(run.samples.to_string());
                                ui.label(if run.warnings.is_empty() {
                                    "-".to_string()
                                } else {
                                    run.warnings.join("; ")
                                });
                                ui.end_row();
                            }
                        });
                }
                if ui.button(i18n::tr("Bu turun koşularını yenile")).clicked() {
                    self.refresh_selected_runs();
                    *status = i18n::tr("Koşu listesi yenilendi");
                }
            }
        });
    }

    fn ui_bench_new_round(&mut self, ui: &mut egui::Ui, status: &mut String) {
        let busy = self.bench_rx.is_some();
        theme::card(ui, |ui| {
            theme::subheading(ui, &i18n::tr("Yeni tur başlat"));
            egui::Grid::new("om_bench_new_round")
                .num_columns(2)
                .spacing([12.0, 8.0])
                .show(ui, |ui| {
                    field(
                        ui,
                        &i18n::tr("Tur adı (ASCII; ör. cs2-ana)"),
                        &mut self.nr_id,
                    );
                    field(ui, &i18n::tr("Oyun"), &mut self.nr_game);
                    field(
                        ui,
                        &i18n::tr("Steam AppID (isteğe bağlı)"),
                        &mut self.nr_appid,
                    );
                    field(ui, &i18n::tr("Sahne"), &mut self.nr_scene);
                    field(ui, &i18n::tr("Ayarlar açıklaması"), &mut self.nr_settings);
                    field(
                        ui,
                        &i18n::tr("Çözünürlük (isteğe bağlı)"),
                        &mut self.nr_resolution,
                    );
                    field(
                        ui,
                        &i18n::tr("Ek sürümler (her satırda anahtar=değer)"),
                        &mut self.nr_versions,
                    );
                    field(
                        ui,
                        &i18n::tr("Log aralığı (ms; 0 = kare modu)"),
                        &mut self.nr_log_interval,
                    );
                    field(
                        ui,
                        &i18n::tr("Log süresi (s, isteğe bağlı)"),
                        &mut self.nr_log_duration,
                    );
                    field(ui, &i18n::tr("Isınma kesimi (s)"), &mut self.nr_warmup);
                    field(
                        ui,
                        &i18n::tr("Anlamlılık eşiği (%)"),
                        &mut self.nr_threshold,
                    );
                    field(ui, &i18n::tr("Not (isteğe bağlı)"), &mut self.nr_notes);
                });
            if ui
                .add_enabled(!busy, egui::Button::new(i18n::tr("Tur başlat")))
                .clicked()
            {
                self.start_bench_round(status);
            }
            theme::muted(
                ui,
                &i18n::tr(
                    "Sürümler, çekirdek/OS/MangoHud sürümleriyle birlikte otomatik kaydedilir.",
                ),
            );
        });
    }

    fn ui_bench_add_run(&mut self, ui: &mut egui::Ui, status: &mut String) {
        let busy = self.bench_rx.is_some();
        theme::card(ui, |ui| {
            theme::subheading(ui, &i18n::tr("Koşu ekle"));
            if self.selected_round.is_empty() {
                theme::muted(ui, &i18n::tr("Önce bir tur seçin veya başlatın."));
            } else {
                theme::muted(
                    ui,
                    &format!("{}: {}", i18n::tr("Seçili tur"), self.selected_round),
                );
            }
            ui.horizontal(|ui| {
                ui.label(i18n::tr("Faz:"));
                ui.radio_value(
                    &mut self.add_phase,
                    Phase::Baseline,
                    i18n::tr("Temel (baseline)"),
                );
                ui.radio_value(
                    &mut self.add_phase,
                    Phase::Candidate,
                    i18n::tr("Aday (candidate)"),
                );
            });
            ui.horizontal(|ui| {
                ui.label(i18n::tr("MangoHud CSV yolu:"));
                ui.add(
                    egui::TextEdit::singleline(&mut self.add_log_path)
                        .desired_width(420.0)
                        .hint_text("/home/kullanici/mangohud.csv"),
                );
                if ui
                    .add_enabled(
                        !busy && !self.selected_round.is_empty(),
                        egui::Button::new(i18n::tr("Koşu ekle")),
                    )
                    .clicked()
                {
                    self.start_bench_add_run(status);
                }
            });
            show_msg(ui, &self.add_msg);
        });
    }

    fn ui_bench_report(&mut self, ui: &mut egui::Ui, status: &mut String) {
        let busy = self.bench_rx.is_some();
        let options: Vec<String> = self
            .rounds
            .iter()
            .filter(|r| r.round_id != self.selected_round)
            .map(|r| r.round_id.clone())
            .collect();
        let report = self.report.clone();
        theme::card(ui, |ui| {
            theme::subheading(ui, &i18n::tr("Rapor ve doğrulama"));
            ui.horizontal(|ui| {
                ui.label(i18n::tr("Birincil tur:"));
                ui.label(
                    egui::RichText::new(if self.selected_round.is_empty() {
                        i18n::tr("seçilmedi")
                    } else {
                        self.selected_round.clone()
                    })
                    .strong(),
                );
                ui.separator();
                ui.label(i18n::tr("Doğrulama turu:"));
                let verify_label = if self.verify_round.is_empty() {
                    i18n::tr("Doğrulama yok")
                } else {
                    self.verify_round.clone()
                };
                egui::ComboBox::from_id_source("om_bench_verify")
                    .selected_text(verify_label)
                    .show_ui(ui, |ui| {
                        if ui
                            .selectable_label(
                                self.verify_round.is_empty(),
                                i18n::tr("Doğrulama yok"),
                            )
                            .clicked()
                        {
                            self.verify_round.clear();
                        }
                        for opt in &options {
                            if ui
                                .selectable_label(self.verify_round == *opt, opt)
                                .clicked()
                            {
                                self.verify_round = opt.clone();
                            }
                        }
                    });
                if ui
                    .add_enabled(
                        !busy && !self.selected_round.is_empty(),
                        egui::Button::new(i18n::tr("Rapor oluştur")),
                    )
                    .clicked()
                {
                    self.start_bench_report(status);
                }
            });
            theme::muted(
                ui,
                &i18n::tr("Doğrulama turu aynı meta ile başlatılmış ve baseline'ı yeniden ölçülmüş olmalıdır."),
            );
            show_msg(ui, &self.report_msg);
            if let Some(report) = report {
                ui.separator();
                let decision = report.final_decision;
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        egui::RichText::new(format!("{}:", i18n::tr("Nihai sonuç")))
                            .strong()
                            .color(theme::TEXT),
                    );
                    ui.label(
                        egui::RichText::new(i18n::tr(decision.label_tr()))
                            .strong()
                            .color(decision_color(decision)),
                    );
                });
                if !report.reasons.is_empty() {
                    theme::muted(ui, &i18n::tr("Gerekçeler:"));
                    for reason in &report.reasons {
                        ui.label(format!("• {reason}"));
                    }
                }
                let mut json_view = self.report_json;
                if ui
                    .checkbox(&mut json_view, i18n::tr("JSON görünümü"))
                    .changed()
                {
                    self.report_json = json_view;
                    self.render_report_output(&report);
                }
                text_output(ui, &self.report_output, 14);
            } else {
                theme::muted(ui, &i18n::tr("Rapor henüz oluşturulmadı."));
            }
        });
    }

    fn ui_bench_analyze(&mut self, ui: &mut egui::Ui, status: &mut String) {
        let busy = self.bench_rx.is_some();
        theme::card(ui, |ui| {
            theme::subheading(ui, &i18n::tr("Tek log analizi"));
            ui.horizontal(|ui| {
                ui.label(i18n::tr("MangoHud CSV yolu:"));
                ui.add(egui::TextEdit::singleline(&mut self.analyze_path).desired_width(320.0));
                ui.label(i18n::tr("Isınma (s):"));
                ui.add(egui::TextEdit::singleline(&mut self.analyze_warmup).desired_width(60.0));
                ui.label(i18n::tr("Log aralığı (ms):"));
                ui.add(egui::TextEdit::singleline(&mut self.analyze_interval).desired_width(60.0));
                if ui
                    .add_enabled(!busy, egui::Button::new(i18n::tr("Analiz et")))
                    .clicked()
                {
                    self.start_bench_analyze(status);
                }
            });
            show_msg(ui, &self.analyze_msg);
            text_output(ui, &self.analyze_output, 10);
        });
    }

    // -----------------------------------------------------------------------
    // 2. aşama — oturumlar ve geri alma
    // -----------------------------------------------------------------------

    fn refresh_sessions(&mut self) {
        match session::list_sessions() {
            Ok(sessions) => {
                self.sessions_loaded = true;
                self.sessions = sessions;
                if !self
                    .sessions
                    .iter()
                    .any(|s| s.session_id == self.selected_session)
                {
                    self.selected_session = self
                        .sessions
                        .first()
                        .map(|s| s.session_id.clone())
                        .unwrap_or_default();
                }
            }
            Err(e) => self.session_msg = format!("✗ {e}"),
        }
    }

    fn restore_selected_session(&mut self, status: &mut String) {
        let sid = self.selected_session.clone();
        if sid.is_empty() {
            self.session_msg = format!("✗ {}", i18n::tr("Önce bir oturum seçin."));
            *status = self.session_msg.clone();
            return;
        }
        match session::restore_session_with(&sid, priv_runner) {
            Ok(res) => {
                self.session_msg = format!(
                    "✓ Oturum {} geri alındı ({} değişiklik, {} işlem).",
                    res.session_id, res.restored_changes, res.operations
                );
                *status = self.session_msg.clone();
                history::record("Oyunmodu geri alma", &format!("oturum {sid}"), true);
            }
            Err(e) => {
                self.session_msg = format!("✗ {e}");
                *status = self.session_msg.clone();
                history::record("Oyunmodu geri alma", &format!("oturum {sid}"), false);
            }
        }
        self.session_confirm = false;
        self.refresh_sessions();
    }

    pub fn ui_sessions(&mut self, ui: &mut egui::Ui, status: &mut String) {
        if !self.sessions_loaded {
            self.refresh_sessions();
        }
        let sessions = self.sessions.clone();
        let before = self.selected_session.clone();
        theme::card(ui, |ui| {
            theme::subheading(ui, &i18n::tr("Oturumlar (2. aşama)"));
            theme::muted(
                ui,
                &i18n::tr(
                    "Geçici değişikliklerin eski değerleri burada saklanır. Sahipsiz (stale) oturumlar çökmüş bir süreçten kalmış olabilir; geri alma root yetkisiyle eski değerleri yazar.",
                ),
            );
            ui.horizontal(|ui| {
                if ui.button(i18n::tr("Yenile")).clicked() {
                    self.session_msg.clear();
                    self.refresh_sessions();
                    *status = i18n::tr("Oturum listesi yenilendi");
                }
            });
            show_msg(ui, &self.session_msg);
            if sessions.is_empty() {
                theme::muted(ui, &i18n::tr("Kayıtlı oturum yok."));
            } else {
                for s in &sessions {
                    ui.horizontal_wrapped(|ui| {
                        ui.selectable_value(
                            &mut self.selected_session,
                            s.session_id.clone(),
                            &s.session_id,
                        );
                        theme::muted(
                            ui,
                            &format!(
                                "{} · {} · {} değişiklik · {}",
                                i18n::tr(session::effective_state_tr(s)),
                                s.created_at,
                                s.changes.len(),
                                s.pid
                                    .map(|p| format!("PID {p}"))
                                    .unwrap_or_else(|| "PID -".to_string())
                            ),
                        );
                    });
                }
            }
        });
        if self.selected_session != before {
            self.session_confirm = false;
            self.session_msg.clear();
        }
        ui.add_space(10.0);

        let selected = self
            .sessions
            .iter()
            .find(|s| s.session_id == self.selected_session)
            .cloned();
        let mut confirm = self.session_confirm;
        let mut restore_clicked = false;
        theme::card(ui, |ui| {
            theme::subheading(ui, &i18n::tr("Oturum ayrıntıları"));
            let Some(s) = selected else {
                theme::muted(ui, &i18n::tr("Oturum seçin."));
                return;
            };
            ui.label(
                egui::RichText::new(&s.session_id)
                    .strong()
                    .color(theme::TEXT),
            );
            ui.label(format!(
                "{}: {} ({})",
                i18n::tr("Durum"),
                i18n::tr(session::effective_state_tr(&s)),
                i18n::tr(s.status.label_tr())
            ));
            ui.label(format!("{}: {}", i18n::tr("Oluşturma"), s.created_at));
            ui.label(format!("{}: {}", i18n::tr("Güncelleme"), s.updated_at));
            if let Some(closed) = &s.closed_at {
                ui.label(format!("{}: {}", i18n::tr("Kapanış"), closed));
            }
            ui.label(format!(
                "PID: {} | {}: {}",
                s.pid
                    .map(|p| p.to_string())
                    .unwrap_or_else(|| "-".to_string()),
                i18n::tr("Komut"),
                s.command
                    .as_ref()
                    .map(|c| c.join(" "))
                    .unwrap_or_else(|| "-".to_string())
            ));
            if !s.changes.is_empty() {
                ui.add_space(4.0);
                ui.label(egui::RichText::new(i18n::tr("Değişiklikler")).strong());
                for c in &s.changes {
                    ui.label(format!("• {}", c.summary_tr()));
                }
                ui.add_space(4.0);
                ui.label(egui::RichText::new(i18n::tr("Geri yazılacak eski değerler")).strong());
                for c in &s.changes {
                    ui.label(format!("• {}", c.restore_summary_tr()));
                }
                let ops = session::pending_restore_ops(&s);
                if let Ok(json) = serde_json::to_string_pretty(&ops) {
                    theme::muted(
                        ui,
                        &i18n::tr("Geri alma işlemleri (JSON, root yardımcısına gidecek):"),
                    );
                    text_output(ui, &json, 4);
                }
            }
            if !s.notes.is_empty() {
                ui.add_space(4.0);
                ui.label(egui::RichText::new(i18n::tr("Notlar")).strong());
                for n in &s.notes {
                    theme::muted(ui, &format!("• {n}"));
                }
            }
            ui.separator();
            match s.status {
                SessionStatus::Active => {
                    theme::warn(
                        ui,
                        &i18n::tr(
                            "Bu işlem root yetkisiyle eski değerleri (ör. /proc/irq/<N>/smp_affinity_list) geri yazar; kalıcı ayar bırakmaz.",
                        ),
                    );
                    if s.pid.is_some_and(session::is_pid_alive) {
                        theme::warn(
                            ui,
                            &i18n::tr(
                                "Oturum sahibi süreç hâlâ çalışıyor; geri alma bu sürecin kullandığı geçici değişiklikleri şimdi geri yazar.",
                            ),
                        );
                    }
                    ui.checkbox(
                        &mut confirm,
                        i18n::tr("Geri alma planını okudum; root işlemini onaylıyorum."),
                    );
                    if ui
                        .add_enabled(
                            confirm,
                            egui::Button::new(i18n::tr("Seçili oturumu geri al (root)")),
                        )
                        .clicked()
                    {
                        restore_clicked = true;
                    }
                }
                SessionStatus::Restored => {
                    theme::ok(ui, &i18n::tr("Bu oturum zaten geri alınmış."));
                }
                SessionStatus::Failed => {
                    theme::muted(
                        ui,
                        &i18n::tr("Bu oturum başarısız kapatılmış; geri alınacak değişiklik yok."),
                    );
                }
            }
        });
        self.session_confirm = confirm;
        if restore_clicked {
            self.restore_selected_session(status);
            self.session_confirm = false;
        }
    }

    // -----------------------------------------------------------------------
    // 4. aşama — gözlem
    // -----------------------------------------------------------------------

    fn start_monitor(&mut self, status: &mut String) {
        if self.mon_rx.is_some() {
            return;
        }
        let interval_ms = match self.mon_interval_ms.trim().parse::<u64>() {
            Ok(v) => v,
            Err(_) => {
                self.mon_msg = format!(
                    "✗ {} '{}'",
                    i18n::tr("Örnekleme aralığı sayı değil:"),
                    self.mon_interval_ms.trim()
                );
                *status = self.mon_msg.clone();
                return;
            }
        };
        let duration_s = match self.mon_duration_s.trim().parse::<f64>() {
            Ok(v) => v,
            Err(_) => {
                self.mon_msg = format!(
                    "✗ {} '{}'",
                    i18n::tr("Gözlem süresi sayı değil:"),
                    self.mon_duration_s.trim()
                );
                *status = self.mon_msg.clone();
                return;
            }
        };
        if let Err(e) = monitor::validate_schedule(duration_s, interval_ms) {
            self.mon_msg = format!("✗ {e}");
            *status = self.mon_msg.clone();
            return;
        }
        let label = non_empty(&self.mon_label);
        let archive = self.mon_archive;
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        self.mon_cancel = Some(Arc::clone(&cancel));
        self.mon_rx = Some(rx);
        self.mon_progress = Some((0, 0.0));
        self.mon_report = None;
        self.mon_output.clear();
        self.mon_msg = format!("{}...", i18n::tr("Gözlem başladı"));
        *status = self.mon_msg.clone();
        std::thread::spawn(move || {
            let mut mon = Monitor::new(SystemRoots::default(), interval_ms, label, None);
            let interval = Duration::from_millis(interval_ms);
            let total = Duration::from_secs_f64(duration_s);
            let start = Instant::now();
            let mut last_sample_t = 0.0_f64;
            let mut samples = 1usize;
            let mut next = interval;
            mon.sample(0.0);
            let _ = tx.send(MonitorMsg::Progress {
                samples,
                elapsed_s: 0.0,
            });
            let mut cancelled = false;
            loop {
                if cancel.load(Ordering::SeqCst) {
                    cancelled = true;
                    break;
                }
                let elapsed = start.elapsed();
                if elapsed >= total {
                    break;
                }
                if elapsed >= next {
                    let t = elapsed.as_secs_f64();
                    if t > last_sample_t + 1e-9 {
                        mon.sample(t);
                        last_sample_t = t;
                        samples += 1;
                        let _ = tx.send(MonitorMsg::Progress {
                            samples,
                            elapsed_s: t,
                        });
                    }
                    // Örnekleme zamanlaması gerçek örnek anına göre ilerler.
                    next = elapsed + interval;
                    continue;
                }
                let wait = (next - elapsed)
                    .min(total - elapsed)
                    .min(Duration::from_millis(50));
                std::thread::sleep(wait);
            }
            let elapsed = start.elapsed().as_secs_f64();
            if elapsed > last_sample_t + 1e-9 {
                mon.sample(elapsed);
            }
            let report = mon.finish(None);
            let _ = tx.send(MonitorMsg::Done {
                report: Box::new(report),
                archive,
                cancelled,
            });
        });
    }

    fn finish_monitor(
        &mut self,
        report: MonitorReport,
        archive: bool,
        cancelled: bool,
        status: &mut String,
    ) {
        let mut report = report;
        let mut archive_err: Option<String> = None;
        let mut archive_note = String::new();
        if archive {
            match monitor::save_report(report.clone()) {
                Ok(saved) => {
                    archive_note = format!(
                        " · {}: {}",
                        i18n::tr("Arşiv"),
                        saved.archive_path.clone().unwrap_or_default()
                    );
                    report = saved;
                }
                Err(e) => archive_err = Some(e.to_string()),
            }
        }
        self.mon_output = if self.mon_json {
            report.to_json_pretty()
        } else {
            report.format_text()
        };
        let title = if cancelled {
            i18n::tr("Gözlem durduruldu")
        } else {
            i18n::tr("Gözlem tamamlandı")
        };
        let summary = format!(
            "{}: {} {} · {:.2} s{}",
            title,
            report.summary.samples,
            i18n::tr("örnek"),
            report.duration_s,
            archive_note
        );
        if let Some(err) = archive_err {
            self.mon_msg = format!("✗ {summary} ({}: {err})", i18n::tr("Arşiv kaydedilemedi"));
        } else {
            self.mon_msg = format!("✓ {summary}");
        }
        *status = self.mon_msg.clone();
        self.mon_report = Some(report);
    }

    fn poll_monitor(&mut self, status: &mut String) {
        let mut msgs = Vec::new();
        let mut disconnected = false;
        if let Some(rx) = &self.mon_rx {
            loop {
                match rx.try_recv() {
                    Ok(m) => msgs.push(m),
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        disconnected = true;
                        break;
                    }
                }
            }
        }
        for msg in msgs {
            match msg {
                MonitorMsg::Progress { samples, elapsed_s } => {
                    if self.mon_rx.is_some() {
                        self.mon_progress = Some((samples, elapsed_s));
                    }
                }
                MonitorMsg::Done {
                    report,
                    archive,
                    cancelled,
                } => {
                    self.mon_rx = None;
                    self.mon_cancel = None;
                    self.mon_progress = None;
                    self.finish_monitor(*report, archive, cancelled, status);
                }
            }
        }
        if disconnected && self.mon_rx.is_some() {
            self.mon_rx = None;
            self.mon_cancel = None;
            self.mon_progress = None;
            self.mon_msg = "✗ Gözlem iş parçacığı sonuç göndermeden kapandı.".to_string();
            *status = self.mon_msg.clone();
        }
    }

    pub fn ui_monitor(&mut self, ui: &mut egui::Ui, status: &mut String) {
        let running = self.mon_rx.is_some();
        let cancel_requested = self
            .mon_cancel
            .as_ref()
            .is_some_and(|c| c.load(Ordering::SeqCst));
        let report = self.mon_report.clone();
        theme::card(ui, |ui| {
            theme::subheading(ui, &i18n::tr("Gözlem (4. aşama)"));
            theme::muted(
                ui,
                &i18n::tr(
                    "CPU, PSI, bellek, IRQ, frekans ve sıcaklık örnekleri salt okunur toplanır; hiçbir ayar değiştirilmez, root gerekmez.",
                ),
            );
            ui.horizontal_wrapped(|ui| {
                ui.label(i18n::tr("Örnekleme aralığı (ms):"));
                ui.add_enabled(
                    !running,
                    egui::TextEdit::singleline(&mut self.mon_interval_ms).desired_width(70.0),
                );
                ui.label(i18n::tr("Süre (s):"));
                ui.add_enabled(
                    !running,
                    egui::TextEdit::singleline(&mut self.mon_duration_s).desired_width(70.0),
                );
                ui.label(i18n::tr("Etiket (isteğe bağlı):"));
                ui.add_enabled(
                    !running,
                    egui::TextEdit::singleline(&mut self.mon_label).desired_width(180.0),
                );
                ui.add_enabled(
                    !running,
                    egui::Checkbox::new(&mut self.mon_archive, i18n::tr("Raporu arşivle")),
                );
            });
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(!running, egui::Button::new(i18n::tr("Başlat")))
                    .clicked()
                {
                    self.start_monitor(status);
                }
                if ui
                    .add_enabled(
                        running && !cancel_requested,
                        egui::Button::new(i18n::tr("Durdur")),
                    )
                    .clicked()
                {
                    if let Some(cancel) = &self.mon_cancel {
                        cancel.store(true, Ordering::SeqCst);
                    }
                    self.mon_msg = format!("{}...", i18n::tr("Durduruluyor"));
                    *status = self.mon_msg.clone();
                }
                if running {
                    ui.spinner();
                    if let Some((samples, elapsed)) = self.mon_progress {
                        theme::muted(
                            ui,
                            &format!(
                                "{}: {} · {:.1} / {} s",
                                i18n::tr("Örnek"),
                                samples,
                                elapsed,
                                self.mon_duration_s.trim()
                            ),
                        );
                    }
                }
            });
            theme::muted(
                ui,
                &i18n::tr("Sarmalanan komutla gözlem için CLI: oyunmodu olc -- <komut>"),
            );
            show_msg(ui, &self.mon_msg);
            if let Some(report) = report {
                ui.separator();
                let mut json_view = self.mon_json;
                if ui
                    .checkbox(&mut json_view, i18n::tr("JSON görünümü"))
                    .changed()
                {
                    self.mon_json = json_view;
                    self.mon_output = if json_view {
                        report.to_json_pretty()
                    } else {
                        report.format_text()
                    };
                }
                if !report.warnings.is_empty() {
                    for w in &report.warnings {
                        theme::warn(ui, &format!("• {w}"));
                    }
                }
                text_output(ui, &self.mon_output, 16);
            } else {
                theme::muted(ui, &i18n::tr("Gözlem raporu yok."));
            }
        });
    }

    // -----------------------------------------------------------------------
    // 5. aşama — CPU izolasyonu
    // -----------------------------------------------------------------------

    fn build_isolation_plan(&mut self, status: &mut String) {
        let command = match isolate::split_command_line(&self.iso_command) {
            Ok(v) => v,
            Err(e) => {
                self.iso_msg = format!("✗ {e}");
                *status = self.iso_msg.clone();
                return;
            }
        };
        if command.is_empty() {
            self.iso_msg = format!("✗ {}", i18n::tr("Çalıştırılacak komut gerekli."));
            *status = self.iso_msg.clone();
            return;
        }
        let choice = if self.iso_cpular.trim().is_empty() {
            CpuChoice::Auto
        } else {
            match topology::parse_cpu_list_strict(self.iso_cpular.trim()) {
                Ok(cpus) => CpuChoice::Explicit(cpus),
                Err(e) => {
                    self.iso_msg = format!("✗ {e}");
                    *status = self.iso_msg.clone();
                    return;
                }
            }
        };
        match isolate::plan_isolation(
            &SystemRoots::default(),
            &isolate::host_env(),
            &choice,
            &command,
        ) {
            Ok(plan) => {
                self.iso_output = plan.format_text();
                self.iso_msg = if plan.applicable {
                    format!(
                        "{}: {} → {}",
                        i18n::tr("Plan hazır"),
                        i18n::tr("oyun CPU'ları"),
                        plan.game_list
                    )
                } else {
                    format!("✗ {}", i18n::tr("İzolasyon planı bu sistemde uygulanamaz."))
                };
                *status = self.iso_msg.clone();
                self.iso_plan = Some(plan);
            }
            Err(e) => {
                self.iso_plan = None;
                self.iso_output.clear();
                self.iso_msg = format!("✗ {e}");
                *status = self.iso_msg.clone();
            }
        }
    }

    fn run_isolation(&mut self, status: &mut String) {
        if self.iso_rx.is_some() {
            return;
        }
        let Some(plan) = self.iso_plan.clone() else {
            self.iso_msg = format!("✗ {}", i18n::tr("Önce plan oluşturun."));
            *status = self.iso_msg.clone();
            return;
        };
        if !plan.applicable {
            self.iso_msg = format!("✗ {}", i18n::tr("İzolasyon planı bu sistemde uygulanamaz."));
            *status = self.iso_msg.clone();
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.iso_rx = Some(rx);
        self.iso_running = true;
        self.iso_msg = format!("{}...", i18n::tr("İzole komut çalışıyor"));
        *status = self.iso_msg.clone();
        std::thread::spawn(move || {
            let res = isolate::run_plan_with(&plan, isolate::run_argv).map_err(|e| e.to_string());
            let _ = tx.send(res);
        });
    }

    fn poll_isolate(&mut self, status: &mut String) {
        let mut done = None;
        let mut disconnected = false;
        if let Some(rx) = &self.iso_rx {
            match rx.try_recv() {
                Ok(res) => done = Some(res),
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => disconnected = true,
            }
        }
        if let Some(res) = done {
            self.iso_rx = None;
            self.iso_running = false;
            match res {
                Ok(code) => {
                    self.iso_msg = format!(
                        "✓ {}: {}",
                        i18n::tr("İzole komut tamamlandı, çıkış kodu"),
                        code
                    );
                    *status = self.iso_msg.clone();
                    history::record(
                        "Oyunmodu izolasyon",
                        &format!("çıkış kodu {code}"),
                        code == 0,
                    );
                }
                Err(e) => {
                    self.iso_msg = format!("✗ {e}");
                    *status = self.iso_msg.clone();
                    history::record("Oyunmodu izolasyon", "başarısız", false);
                }
            }
        } else if disconnected {
            self.iso_rx = None;
            self.iso_running = false;
            self.iso_msg = "✗ İzolasyon iş parçacığı sonuç göndermeden kapandı.".to_string();
            *status = self.iso_msg.clone();
        }
    }

    pub fn ui_isolation(&mut self, ui: &mut egui::Ui, status: &mut String) {
        let running = self.iso_rx.is_some();
        let mut changed = false;
        theme::card(ui, |ui| {
            theme::subheading(ui, &i18n::tr("CPU İzolasyonu (5. aşama)"));
            theme::muted(
                ui,
                &i18n::tr(
                    "Oyun ayrılmış CPU'larda geçici bir systemd kapsamında çalışır. Root kullanılmaz, kalıcı ayar yazılmaz, gerçek zamanlı (RT) öncelik verilmez.",
                ),
            );
            ui.horizontal(|ui| {
                ui.label(i18n::tr("Oyun CPU listesi (boş = otomatik):"));
                changed |= ui
                    .add_enabled(
                        !running,
                        egui::TextEdit::singleline(&mut self.iso_cpular)
                            .desired_width(140.0)
                            .hint_text("0-3,8"),
                    )
                    .changed();
            });
            ui.horizontal(|ui| {
                ui.label(i18n::tr("Komut satırı (tırnaklı argümanlar; kabuk yok):"));
                changed |= ui
                    .add_enabled(
                        !running,
                        egui::TextEdit::singleline(&mut self.iso_command)
                            .desired_width(460.0)
                            .hint_text("cs2 -novid +fps_max 300"),
                    )
                    .changed();
            });
            if changed {
                self.iso_plan = None;
                self.iso_output.clear();
                self.iso_msg.clear();
            }
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(!running, egui::Button::new(i18n::tr("Plan oluştur")))
                    .clicked()
                {
                    self.build_isolation_plan(status);
                }
                let can_run = !running && self.iso_plan.as_ref().is_some_and(|p| p.applicable);
                if ui
                    .add_enabled(can_run, egui::Button::new(i18n::tr("İzole çalıştır")))
                    .clicked()
                {
                    self.run_isolation(status);
                }
                if running {
                    ui.spinner();
                    theme::muted(ui, &i18n::tr("Komut çalışıyor..."));
                }
            });
            show_msg(ui, &self.iso_msg);
            if self.iso_plan.as_ref().is_some_and(|p| !p.applicable) {
                theme::warn(ui, &i18n::tr("İzolasyon planı bu sistemde uygulanamaz."));
            }
            if self.iso_plan.is_some() {
                theme::muted(
                    ui,
                    &i18n::tr(
                        "Komut normal kullanıcı olarak çalışır; systemd-run kapsamı komut bitince kalkar. Çıktıyı terminalde görmek için CLI kullanın.",
                    ),
                );
            }
            text_output(ui, &self.iso_output, 12);
        });
    }

    // -----------------------------------------------------------------------
    // 6. aşama — IRQ yönlendirme
    // -----------------------------------------------------------------------

    fn build_irq_plan(&mut self, status: &mut String) {
        let target = match topology::parse_cpu_list_strict(self.irq_target.trim()) {
            Ok(v) => v,
            Err(e) => {
                self.irq_msg = format!("✗ {e}");
                *status = self.irq_msg.clone();
                return;
            }
        };
        let selection = match self.irq_mode {
            IrqMode::Gpu => IrqSelection::Gpu,
            IrqMode::Explicit => match parse_irq_numbers(&self.irq_irqs) {
                Ok(v) => IrqSelection::Irqs(v),
                Err(e) => {
                    self.irq_msg = format!("✗ {e}");
                    *status = self.irq_msg.clone();
                    return;
                }
            },
        };
        match irqroute::plan_irq_move_with(
            &SystemRoots::default(),
            &target,
            &selection,
            self.irq_allow_shared,
        ) {
            Ok(plan) => {
                self.irq_output = plan.format_text();
                self.irq_msg = if plan.selected == 0 {
                    format!(
                        "✗ {}",
                        i18n::tr("Seçili IRQ hattı yok; uygulanacak değişiklik bulunmuyor.")
                    )
                } else {
                    format!(
                        "{}: {}/{} {}",
                        i18n::tr("Plan hazır"),
                        plan.selected,
                        plan.lines.len(),
                        i18n::tr("hat seçildi")
                    )
                };
                *status = self.irq_msg.clone();
                self.irq_plan = Some(plan);
            }
            Err(e) => {
                self.irq_plan = None;
                self.irq_output.clear();
                self.irq_msg = format!("✗ {e}");
                *status = self.irq_msg.clone();
            }
        }
        self.irq_confirm = false;
    }

    fn apply_irq_plan(&mut self, status: &mut String) {
        let Some(plan) = self.irq_plan.clone() else {
            self.irq_msg = format!("✗ {}", i18n::tr("Önce plan oluşturun."));
            *status = self.irq_msg.clone();
            return;
        };
        match irqroute::apply_plan_with(&plan, None, None, priv_runner) {
            Ok(outcome) => {
                let sid = outcome.session.session_id.clone();
                self.irq_msg = format!(
                    "✓ {} {} | {} {} | {}: oyunmodu geri-al --oturum {} --uygula",
                    outcome.applied_lines,
                    i18n::tr("hat uygulandı"),
                    i18n::tr("oturum"),
                    sid,
                    i18n::tr("Geri alma"),
                    sid
                );
                *status = format!("✓ IRQ uygulandı: oturum {sid}");
                history::record(
                    "Oyunmodu IRQ yönlendirme",
                    &format!("oturum {sid}, {} hat", outcome.applied_lines),
                    true,
                );
                // Yeni oturum Oturumlar sekmesinde hemen seçili gelir.
                self.selected_session = sid.clone();
            }
            Err(e) => {
                self.irq_msg = format!("✗ {e}");
                *status = self.irq_msg.clone();
                history::record("Oyunmodu IRQ yönlendirme", "başarısız", false);
            }
        }
        self.irq_confirm = false;
        self.refresh_sessions();
    }

    pub fn ui_irq(&mut self, ui: &mut egui::Ui, status: &mut String) {
        let mut changed = false;
        theme::card(ui, |ui| {
            theme::subheading(ui, &i18n::tr("IRQ Yönlendirme (6. aşama)"));
            theme::muted(
                ui,
                &i18n::tr(
                    "Plan salt okunurdur. Uygulama yalnızca açık onayla ve root yardımcısı üzerinden /proc/irq/<N>/smp_affinity_list dosyalarına yazılır; kalıcı ayar yapılmaz.",
                ),
            );
            ui.horizontal(|ui| {
                ui.label(i18n::tr("Hedef CPU listesi (ör. 8-11):"));
                changed |= ui.text_edit_singleline(&mut self.irq_target).changed();
            });
            ui.horizontal(|ui| {
                ui.label(i18n::tr("Seçim:"));
                changed |= ui
                    .radio_value(
                        &mut self.irq_mode,
                        IrqMode::Gpu,
                        i18n::tr("GPU IRQ hatları"),
                    )
                    .changed();
                changed |= ui
                    .radio_value(
                        &mut self.irq_mode,
                        IrqMode::Explicit,
                        i18n::tr("Belirli IRQ numaraları"),
                    )
                    .changed();
            });
            if self.irq_mode == IrqMode::Explicit {
                ui.horizontal(|ui| {
                    ui.label(i18n::tr("IRQ numaraları (virgül/boşlukla):"));
                    changed |= ui.text_edit_singleline(&mut self.irq_irqs).changed();
                });
            }
            changed |= ui
                .checkbox(
                    &mut self.irq_allow_shared,
                    i18n::tr("Paylaşımlı hatları da dahil et (diğer aygıtları etkileyebilir)"),
                )
                .changed();
            if changed {
                self.irq_plan = None;
                self.irq_confirm = false;
                self.irq_output.clear();
                self.irq_msg.clear();
            }
            if ui.button(i18n::tr("Plan oluştur")).clicked() {
                self.build_irq_plan(status);
            }
            show_msg(ui, &self.irq_msg);
            text_output(ui, &self.irq_output, 12);
        });

        let plan = self.irq_plan.clone();
        if let Some(plan) = plan {
            ui.add_space(10.0);
            let mut confirm = self.irq_confirm;
            let mut apply_clicked = false;
            theme::card(ui, |ui| {
                theme::subheading(ui, &i18n::tr("Uygulama (root)"));
                if plan.selected == 0 {
                    theme::warn(
                        ui,
                        &i18n::tr("Seçili IRQ hattı yok; uygulanacak değişiklik bulunmuyor."),
                    );
                    return;
                }
                theme::warn(
                    ui,
                    &i18n::tr(
                        "Dikkat: Uygulama root yetkisiyle /proc/irq/<N>/smp_affinity_list dosyalarını geçici olarak değiştirir. Eski CPU listeleri oturum kaydına yazılır; kalıcı ayar yapılmaz. GUI'de sarmalanan komut olmadığından değişiklikler siz geri alana kadar etkin kalır. Geri alma: Oturumlar sekmesi veya `oyunmodu geri-al --oturum <ID> --uygula`.",
                    ),
                );
                theme::muted(
                    ui,
                    &format!(
                        "{}: {} ({}) | {}: {}",
                        i18n::tr("Hedef CPU'lar"),
                        plan.target_list,
                        topology::format_cpu_list(&plan.target_cpus),
                        i18n::tr("Seçili hat"),
                        plan.selected
                    ),
                );
                ui.checkbox(
                    &mut confirm,
                    i18n::tr("Planı ve geri alma adımını okudum; root işlemini onaylıyorum."),
                );
                if ui
                    .add_enabled(
                        confirm,
                        egui::Button::new(i18n::tr("IRQ değişikliklerini uygula (root)")),
                    )
                    .clicked()
                {
                    apply_clicked = true;
                }
            });
            self.irq_confirm = confirm;
            if apply_clicked {
                self.apply_irq_plan(status);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Ortak yardımcılar
// ---------------------------------------------------------------------------

fn field(ui: &mut egui::Ui, label: &str, value: &mut String) {
    ui.label(label);
    ui.add(egui::TextEdit::singleline(value).desired_width(360.0));
    ui.end_row();
}

fn text_output(ui: &mut egui::Ui, text: &str, rows: usize) {
    if text.trim().is_empty() {
        return;
    }
    let mut copy = text.to_string();
    ui.add(
        egui::TextEdit::multiline(&mut copy)
            .desired_rows(rows)
            .font(egui::TextStyle::Monospace)
            .desired_width(f32::INFINITY),
    );
}

fn show_msg(ui: &mut egui::Ui, msg: &str) {
    if msg.is_empty() {
        return;
    }
    if msg.starts_with('✓') {
        theme::ok(ui, msg);
    } else if msg.starts_with('✗') {
        theme::err(ui, msg);
    } else {
        theme::muted(ui, msg);
    }
}

fn non_empty(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn parse_f64_or(raw: &str, default: f64, name: &str) -> Result<f64, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(default);
    }
    trimmed
        .parse::<f64>()
        .map_err(|_| format!("{name} sayı değil: '{trimmed}'"))
}

fn parse_opt_f64(raw: &str, name: &str) -> Result<Option<f64>, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    trimmed
        .parse::<f64>()
        .map(Some)
        .map_err(|_| format!("{name} sayı değil: '{trimmed}'"))
}

fn parse_opt_u32(raw: &str, name: &str) -> Result<Option<u32>, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    trimmed
        .parse::<u32>()
        .map(Some)
        .map_err(|_| format!("{name} pozitif tam sayı değil: '{trimmed}'"))
}

fn parse_version_lines(raw: &str) -> Result<Vec<(String, String)>, String> {
    let mut out = Vec::new();
    for line in raw.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let (key, value) = bench::parse_version_arg(line).map_err(|e| e.to_string())?;
        out.push((key, value));
    }
    Ok(out)
}

fn parse_irq_numbers(raw: &str) -> Result<Vec<u32>, String> {
    let mut out = Vec::new();
    for part in raw.split(|c: char| c == ',' || c == ';' || c.is_whitespace()) {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        let n: u32 = part
            .parse()
            .map_err(|_| format!("Geçersiz IRQ numarası: '{part}'"))?;
        if n == 0 || n > 65_535 {
            return Err(format!("IRQ numarası 1-65535 aralığında olmalı: {n}"));
        }
        out.push(n);
    }
    if out.is_empty() {
        return Err("En az bir IRQ numarası girin.".to_string());
    }
    out.sort_unstable();
    out.dedup();
    Ok(out)
}

fn decision_color(decision: bench::FinalDecision) -> egui::Color32 {
    use bench::FinalDecision;
    match decision {
        FinalDecision::ConfirmedGain => theme::SUCCESS,
        FinalDecision::ConfirmedRegression => theme::DANGER,
        FinalDecision::Ambiguous => theme::WARNING,
        FinalDecision::VerificationRequired => theme::INFO,
        FinalDecision::InsufficientData => theme::MUTED,
    }
}

/// CLI'daki `priv_runner` ile aynı hata çözümlemesi: ayrıcalıklı yardımcıya
/// işlem listesini yollar ve başarısızlıkta anlaşılır bir hata döndürür.
fn priv_runner(ops: &[serde_json::Value]) -> Result<(), String> {
    let res = privops::run_ops_sync(ops, 120, true);
    if res.ok {
        return Ok(());
    }
    if !res.error.is_empty() {
        return Err(res.error);
    }
    if let Some(idx) = res.failed_at() {
        let message = res
            .results
            .get(idx)
            .and_then(|r| r.get("message"))
            .and_then(|v| v.as_str())
            .unwrap_or("bilinmeyen hata");
        return Err(format!("işlem #{} başarısız: {message}", idx + 1));
    }
    Err(format!(
        "ayrıcalıklı yardımcı başarısız (çıkış kodu {})",
        res.code
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numeric_and_version_parsers_validate_inputs() {
        assert_eq!(parse_f64_or("", 1.0, "x").unwrap(), 1.0);
        assert_eq!(parse_f64_or(" 2.5 ", 1.0, "x").unwrap(), 2.5);
        assert!(parse_f64_or("abc", 1.0, "x").is_err());
        assert_eq!(parse_opt_f64(" ", "x").unwrap(), None);
        assert_eq!(parse_opt_f64("12.5", "x").unwrap(), Some(12.5));
        assert_eq!(parse_opt_u32("", "x").unwrap(), None);
        assert_eq!(parse_opt_u32("730", "x").unwrap(), Some(730));
        assert!(parse_opt_u32("-1", "x").is_err());
        assert_eq!(non_empty("  "), None);
        assert_eq!(non_empty(" not "), Some("not".to_string()));
        assert_eq!(
            parse_version_lines(" surucu=nvidia-580 \n\nkernel=7.4 \n").unwrap(),
            vec![
                ("surucu".to_string(), "nvidia-580".to_string()),
                ("kernel".to_string(), "7.4".to_string()),
            ]
        );
        assert!(parse_version_lines("bozuk").is_err());
    }

    #[test]
    fn headless_render_and_monitor_archive_workflow() {
        use crate::core::paths::{EnvGuard, TEST_ENV_LOCK};
        let _lock = TEST_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!(
            "abrek-oyunmodu-panels-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let state_dir = dir.join("state");
        let env = EnvGuard::set(&[
            ("ABREK_STATE_DIR", state_dir.to_string_lossy().to_string()),
            (
                "ABREK_CONFIG_DIR",
                dir.join("config").to_string_lossy().to_string(),
            ),
        ]);

        // Fikstür oturum: gerçek /proc veya root işlemi yok, yalnızca durum dizini.
        let sess = session::create_session(
            Some(std::process::id()),
            Some(vec!["true".to_string()]),
            vec![session::SessionChange::IrqAffinity {
                irq: 99,
                labels: "fixture".to_string(),
                old_cpus: "0".to_string(),
                new_cpus: "1".to_string(),
            }],
            vec!["headless test".to_string()],
        )
        .unwrap();

        let ctx = egui::Context::default();
        let render = |panels: &mut OyunmoduPanels, status: &mut String| {
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        panels.ui_benchmark(ui, status);
                        panels.ui_sessions(ui, status);
                        panels.ui_monitor(ui, status);
                        panels.ui_isolation(ui, status);
                        panels.ui_irq(ui, status);
                    });
                });
            });
        };

        let mut panels = OyunmoduPanels::new();
        let mut status = String::new();
        render(&mut panels, &mut status);
        assert!(panels.rounds.is_empty());
        assert_eq!(panels.sessions.len(), 1);
        assert_eq!(panels.sessions[0].session_id, sess.session_id);
        assert!(!panels.is_busy());
        assert!(panels.session_msg.is_empty());

        // 4. aşama arka plan gözlemi: salt okunur /proc örnekleri + geçici dizine arşiv.
        panels.mon_interval_ms = "50".to_string();
        panels.mon_duration_s = "0.25".to_string();
        panels.mon_label = "headless".to_string();
        panels.mon_archive = true;
        panels.start_monitor(&mut status);
        assert!(panels.is_busy());
        let deadline = Instant::now() + Duration::from_secs(5);
        while panels.is_busy() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
            panels.poll(&mut status);
        }
        render(&mut panels, &mut status);
        assert!(
            !panels.is_busy(),
            "gözlem işi zamanında bitmedi: {}",
            panels.mon_msg
        );
        let report = panels.mon_report.as_ref().expect("gözlem raporu yok");
        assert!(
            report.summary.samples >= 2,
            "yetersiz örnek: {}",
            report.summary.samples
        );
        assert!(!panels.mon_output.is_empty());
        let archive_path = report
            .archive_path
            .clone()
            .expect("arşiv yolu raporlanmadı");
        assert!(
            std::path::Path::new(&archive_path).exists(),
            "arşiv dosyası yok: {archive_path}"
        );
        assert!(
            std::path::Path::new(&archive_path).starts_with(&state_dir),
            "arşiv durum dizini dışında: {archive_path}"
        );

        // Geçersiz plan girdileri arayüzü çökertmeden hata mesajına dönüşmeli.
        panels.iso_command = "\"dengelenmemiş".to_string();
        panels.build_isolation_plan(&mut status);
        assert!(panels.iso_plan.is_none());
        assert!(panels.iso_msg.starts_with('✗'));
        panels.irq_target = "geçersiz".to_string();
        panels.build_irq_plan(&mut status);
        assert!(panels.irq_plan.is_none());
        assert!(panels.irq_msg.starts_with('✗'));

        drop(env);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn irq_number_parser_dedupes_and_rejects_out_of_range() {
        assert_eq!(parse_irq_numbers("17, 16 17;18").unwrap(), vec![16, 17, 18]);
        assert!(parse_irq_numbers("").is_err());
        assert!(parse_irq_numbers("0").is_err());
        assert!(parse_irq_numbers("70000").is_err());
        assert!(parse_irq_numbers("abc").is_err());
    }
}
