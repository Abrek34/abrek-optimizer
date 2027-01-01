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
use std::collections::VecDeque;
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
use crate::oyunmodu::procrun::{self, CaptureOutcome};
use crate::oyunmodu::session::{self, Session, SessionStatus};
use crate::oyunmodu::topology;
use crate::ui::file_dialog::{DialogResult, FileDialog};
use crate::ui::theme;

#[derive(Clone, Copy, PartialEq, Eq)]
enum IrqMode {
    Gpu,
    Explicit,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DialogTarget {
    None,
    AddLog,
    AnalyzeLog,
    ExportBenchReport,
    ExportAnalyzeReport,
    ExportMonitorReport,
    ExportDiscoveryReport,
}

const MAX_LOG_LINES: usize = 1000;
const MAX_LOG_LINE_CHARS: usize = 4096;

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
    Output(String),
    Done {
        report: Box<MonitorReport>,
        archive: bool,
        cancelled: bool,
    },
    Failed(String),
}

enum IsoMsg {
    Output(String),
    Done(Result<CaptureOutcome, String>),
}

enum IrqMsg {
    Started {
        session_id: String,
        applied_lines: usize,
    },
    Restoring {
        session_id: String,
    },
    Output(String),
    Done {
        session_id: String,
        applied_lines: usize,
        command_exit_code: Option<i32>,
        cancelled: bool,
        restored: Option<Result<(), String>>,
        command_error: Option<String>,
    },
    Failed(String),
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
    analyze_file_msg: String,
    analyze_json: bool,
    analyze_stats: Option<LogStats>,
    analyze_output: String,
    verify_round: String,
    report: Option<ComparisonReport>,
    report_json: bool,
    report_output: String,
    report_msg: String,
    report_file_msg: String,

    // 2. aşama — oturumlar
    sessions_loaded: bool,
    sessions: Vec<Session>,
    selected_session: String,
    session_confirm: bool,
    session_msg: String,
    session_rx: Option<mpsc::Receiver<Result<session::RestoreResult, String>>>,

    // 4. aşama — gözlem
    mon_interval_ms: String,
    mon_duration_s: String,
    mon_label: String,
    mon_archive: bool,
    mon_command: String,
    mon_command_active: bool,
    mon_command_log: VecDeque<String>,
    mon_rx: Option<mpsc::Receiver<MonitorMsg>>,
    mon_cancel: Option<Arc<AtomicBool>>,
    mon_progress: Option<(usize, f64)>,
    mon_report: Option<MonitorReport>,
    mon_output: String,
    mon_json: bool,
    mon_msg: String,
    mon_file_msg: String,

    // 5. aşama — CPU izolasyonu
    iso_cpular: String,
    iso_command: String,
    iso_plan: Option<IsolationPlan>,
    iso_rx: Option<mpsc::Receiver<IsoMsg>>,
    iso_cancel: Option<Arc<AtomicBool>>,
    iso_msg: String,
    iso_output: String,
    iso_log: VecDeque<String>,

    // 6. aşama — IRQ yönlendirme
    irq_target: String,
    irq_mode: IrqMode,
    irq_irqs: String,
    irq_allow_shared: bool,
    irq_command: String,
    irq_plan: Option<IrqPlan>,
    irq_confirm: bool,
    irq_msg: String,
    irq_output: String,
    irq_rx: Option<mpsc::Receiver<IrqMsg>>,
    irq_cancel: Option<Arc<AtomicBool>>,
    irq_applying: bool,
    irq_command_running: bool,
    irq_restoring: bool,
    irq_log: VecDeque<String>,

    // dosya seçici / dışa aktarma
    file_dialog: FileDialog,
    dialog_target: DialogTarget,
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
            analyze_file_msg: String::new(),
            analyze_json: false,
            analyze_stats: None,
            analyze_output: String::new(),
            verify_round: String::new(),
            report: None,
            report_json: false,
            report_output: String::new(),
            report_msg: String::new(),
            report_file_msg: String::new(),
            sessions_loaded: false,
            sessions: Vec::new(),
            selected_session: String::new(),
            session_confirm: false,
            session_msg: String::new(),
            session_rx: None,
            mon_interval_ms: monitor::DEFAULT_INTERVAL_MS.to_string(),
            mon_duration_s: format!("{:.0}", monitor::DEFAULT_DURATION_S),
            mon_label: String::new(),
            mon_archive: true,
            mon_command: String::new(),
            mon_command_active: false,
            mon_command_log: VecDeque::new(),
            mon_rx: None,
            mon_cancel: None,
            mon_progress: None,
            mon_report: None,
            mon_output: String::new(),
            mon_json: false,
            mon_msg: String::new(),
            mon_file_msg: String::new(),
            iso_cpular: String::new(),
            iso_command: String::new(),
            iso_plan: None,
            iso_rx: None,
            iso_cancel: None,
            iso_msg: String::new(),
            iso_output: String::new(),
            iso_log: VecDeque::new(),
            irq_target: String::new(),
            irq_mode: IrqMode::Gpu,
            irq_irqs: String::new(),
            irq_allow_shared: false,
            irq_command: String::new(),
            irq_plan: None,
            irq_confirm: false,
            irq_msg: String::new(),
            irq_output: String::new(),
            irq_rx: None,
            irq_cancel: None,
            irq_applying: false,
            irq_command_running: false,
            irq_restoring: false,
            irq_log: VecDeque::new(),
            file_dialog: FileDialog::default(),
            dialog_target: DialogTarget::None,
        }
    }

    /// Arka plan işi sürüyorsa arayüzün daha sık yeniden çizilmesini sağlar.
    pub fn is_busy(&self) -> bool {
        self.bench_rx.is_some()
            || self.mon_rx.is_some()
            || self.iso_rx.is_some()
            || self.session_rx.is_some()
            || self.irq_rx.is_some()
    }

    /// Kapatma isteği sırasında beklenmesi gereken işlem/çocuk süreç var mı.
    ///
    /// Root işlemleri (`pkexec`), izole komut, komut sarmalı gözlem ve IRQ
    /// sarmalı komut sürerken pencere kapatılırsa geri alma yarıda kalabilir;
    /// bu yüzden kapatma, işlem güvenle bitene kadar ertelenir.
    pub fn blocks_close(&self) -> bool {
        self.session_rx.is_some()
            || self.irq_rx.is_some()
            || self.iso_rx.is_some()
            || (self.mon_rx.is_some() && self.mon_command_active)
    }

    /// Kapatma ertelendiğinde çalışan işlemlere durma isteği gönderir.
    pub fn request_stop_for_close(&mut self, status: &mut String) {
        let mut asked = false;
        if let Some(cancel) = &self.iso_cancel {
            if !cancel.load(Ordering::SeqCst) {
                cancel.store(true, Ordering::SeqCst);
                self.iso_msg = format!("{}...", i18n::tr("Durduruluyor"));
                asked = true;
            }
        }
        if let Some(cancel) = &self.mon_cancel {
            if self.mon_command_active && !cancel.load(Ordering::SeqCst) {
                cancel.store(true, Ordering::SeqCst);
                self.mon_msg = format!("{}...", i18n::tr("Durduruluyor"));
                asked = true;
            }
        }
        if let Some(cancel) = &self.irq_cancel {
            // Komut sarmalı varsa root uygulama/onay aşamasında bile iptal
            // isteği işaretlenir; komut başlatılmaz, uygulama tamamlanınca
            // otomatik geri alınır.
            if !cancel.load(Ordering::SeqCst) {
                cancel.store(true, Ordering::SeqCst);
                self.irq_msg = format!("{}...", i18n::tr("Durduruluyor"));
                asked = true;
            }
        }
        *status = if asked {
            i18n::tr(
                "Arka plan işlemi durduruluyor; geri alma tamamlanınca pencereyi kapatabilirsiniz.",
            )
            .to_string()
        } else {
            i18n::tr("Arka plan işlemi sürüyor; tamamlanmasını bekleyin.").to_string()
        };
    }

    /// Arka plan iş parçacıklarından gelen sonuçları toplar.
    pub fn poll(&mut self, status: &mut String) {
        self.poll_bench(status);
        self.poll_session(status);
        self.poll_monitor(status);
        self.poll_isolate(status);
        self.poll_irq(status);
    }

    /// Dosya seçici/dışa aktarma penceresini çizer ve sonucu ilgili alana yazar.
    pub fn show_file_dialog(&mut self, ctx: &egui::Context, status: &mut String) {
        let res = self.file_dialog.show(ctx);
        let Some(res) = res else {
            return;
        };
        let target = self.dialog_target;
        self.dialog_target = DialogTarget::None;
        match (target, res) {
            (DialogTarget::AddLog, DialogResult::PickedFile(path)) => {
                self.add_log_path = path.to_string_lossy().into_owned();
                self.add_msg.clear();
            }
            (DialogTarget::AnalyzeLog, DialogResult::PickedFile(path)) => {
                self.analyze_path = path.to_string_lossy().into_owned();
                self.analyze_msg.clear();
                self.analyze_file_msg.clear();
            }
            (DialogTarget::ExportBenchReport, DialogResult::SavedFile(path)) => {
                self.report_file_msg =
                    format!("✓ {}: {}", i18n::tr("Rapor kaydedildi"), path.display());
                *status = self.report_file_msg.clone();
            }
            (DialogTarget::ExportAnalyzeReport, DialogResult::SavedFile(path)) => {
                self.analyze_file_msg =
                    format!("✓ {}: {}", i18n::tr("Rapor kaydedildi"), path.display());
                *status = self.analyze_file_msg.clone();
            }
            (DialogTarget::ExportMonitorReport, DialogResult::SavedFile(path)) => {
                self.mon_file_msg =
                    format!("✓ {}: {}", i18n::tr("Rapor kaydedildi"), path.display());
                *status = self.mon_file_msg.clone();
            }
            (DialogTarget::ExportDiscoveryReport, DialogResult::SavedFile(path)) => {
                *status = format!("✓ {}: {}", i18n::tr("Rapor kaydedildi"), path.display());
            }
            _ => {}
        }
    }

    fn pick_csv(&mut self, target: DialogTarget, current: &str) {
        let start = non_empty(current).map(PathBuf::from);
        self.dialog_target = target;
        self.file_dialog.open_csv(start.as_deref());
    }

    /// Ana penceredeki Sistem Analizi raporu için dışa aktarma penceresini açar.
    pub fn open_discovery_export(&mut self, default_name: String, content: String) {
        self.open_export_dialog(DialogTarget::ExportDiscoveryReport, default_name, content);
    }

    fn open_export_dialog(&mut self, target: DialogTarget, default_name: String, content: String) {
        self.dialog_target = target;
        match target {
            DialogTarget::ExportBenchReport => self.report_file_msg.clear(),
            DialogTarget::ExportAnalyzeReport => self.analyze_file_msg.clear(),
            DialogTarget::ExportMonitorReport => self.mon_file_msg.clear(),
            _ => {}
        }
        self.file_dialog.open_save(&default_name, content);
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
            self.bench_msg = format!(
                "✗ {}",
                i18n::tr("Kıyaslama iş parçacığı sonuç göndermeden kapandı.")
            );
            *status = self.bench_msg.clone();
        }
    }

    fn handle_bench_msg(&mut self, msg: BenchMsg, status: &mut String) {
        match msg {
            BenchMsg::RoundStarted(Ok(meta)) => {
                let id = meta.round_id.clone();
                self.bench_msg = i18n::tr_with("✓ Tur oluşturuldu: {id}", &[("id", &id)]);
                *status = self.bench_msg.clone();
                self.report = None;
                self.report_output.clear();
                self.report_msg.clear();
                self.report_file_msg.clear();
                self.verify_round.clear();
                self.selected_round = id;
                self.refresh_rounds_data();
            }
            BenchMsg::RoundStarted(Err(e)) => {
                self.bench_msg = format!("✗ {e}");
                *status = self.bench_msg.clone();
            }
            BenchMsg::RunAdded(Ok(meta)) => {
                let mut text = i18n::tr_with(
                    "✓ Koşu eklendi: {run} (sıra {order}, {samples} örnek)",
                    &[
                        ("run", &meta.run_id),
                        ("order", &meta.order_index.to_string()),
                        ("samples", &meta.samples.to_string()),
                    ],
                );
                for w in &meta.warnings {
                    text.push_str(&format!("\n  - {w}"));
                }
                self.add_msg = text;
                *status = i18n::tr_with(
                    "Koşu eklendi: {run} ({samples} örnek)",
                    &[
                        ("run", &meta.run_id),
                        ("samples", &meta.samples.to_string()),
                    ],
                );
                self.report = None;
                self.report_output.clear();
                self.report_msg = i18n::tr("Tur değişti; raporu yeniden oluşturun.").to_string();
                self.report_file_msg.clear();
                self.refresh_selected_runs();
            }
            BenchMsg::RunAdded(Err(e)) => {
                self.add_msg = format!("✗ {e}");
                *status = self.add_msg.clone();
            }
            BenchMsg::ReportReady(Ok(report)) => {
                self.report_file_msg.clear();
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
                self.analyze_file_msg.clear();
                self.analyze_stats = Some((*stats).clone());
                self.render_analyze_output();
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

    fn render_analyze_output(&mut self) {
        let Some(stats) = &self.analyze_stats else {
            self.analyze_output.clear();
            return;
        };
        self.analyze_output = if self.analyze_json {
            serde_json::to_string_pretty(stats).unwrap_or_else(|_| "{}".to_string())
        } else {
            bench::format_stats_text(stats)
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
        let log_interval_ms =
            match parse_f64_or(&self.nr_log_interval, 0.0, &i18n::tr("Log aralığı (ms)")) {
                Ok(v) => v,
                Err(e) => {
                    self.bench_msg = format!("✗ {e}");
                    *status = self.bench_msg.clone();
                    return;
                }
            };
        let log_duration_s = match parse_opt_f64(&self.nr_log_duration, &i18n::tr("Log süresi (s)"))
        {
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
        self.report_file_msg.clear();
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
        self.report_file_msg.clear();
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
        self.report_file_msg.clear();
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
        let warmup = match parse_f64_or(&self.analyze_warmup, 0.0, &i18n::tr("Isınma (s)")) {
            Ok(v) => v,
            Err(e) => {
                self.analyze_msg = format!("✗ {e}");
                *status = self.analyze_msg.clone();
                return;
            }
        };
        let interval =
            match parse_f64_or(&self.analyze_interval, 0.0, &i18n::tr("Log aralığı (ms)")) {
                Ok(v) => v,
                Err(e) => {
                    self.analyze_msg = format!("✗ {e}");
                    *status = self.analyze_msg.clone();
                    return;
                }
            };
        let log = PathBuf::from(raw);
        self.analyze_msg.clear();
        self.analyze_file_msg.clear();
        self.analyze_stats = None;
        self.analyze_output.clear();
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
                            &i18n::tr_with(
                                "{game} · {scene} / {created} · eşik {threshold}%",
                                &[
                                    ("game", &r.game),
                                    ("scene", &r.scene),
                                    ("created", &r.created_at),
                                    ("threshold", &format!("{:.2}", r.min_effect_pct)),
                                ],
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
                    &i18n::tr_with(
                        "Ayarlar: {settings} (sha256: {hash}) · Çözünürlük: {resolution} · Log aralığı: {interval} ms · Isınma: {warmup} s · Eşik: {threshold}%",
                        &[
                            ("settings", &meta.settings),
                            ("hash", &meta.settings_hash),
                            ("resolution", meta.resolution.as_deref().unwrap_or("-")),
                            ("interval", &format!("{:.1}", meta.mangohud_log_interval_ms)),
                            ("warmup", &format!("{:.1}", meta.warmup_cut_s)),
                            ("threshold", &format!("{:.2}", meta.min_effect_pct)),
                        ],
                    ),
                );
                if let Some(dur) = meta.mangohud_log_duration_s {
                    theme::muted(
                        ui,
                        &i18n::tr_with(
                            "Log süresi: {duration} s",
                            &[("duration", &format!("{dur:.1}"))],
                        ),
                    );
                }
                let versions = meta
                    .versions
                    .iter()
                    .map(|(k, v)| format!("{k}={v}"))
                    .collect::<Vec<_>>()
                    .join(", ");
                if !versions.is_empty() {
                    theme::muted(
                        ui,
                        &i18n::tr_with("Sürümler: {versions}", &[("versions", &versions)]),
                    );
                }
                if let Some(n) = &meta.notes {
                    theme::muted(ui, &i18n::tr_with("Not: {n}", &[("n", n)]));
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
                if ui.button(i18n::tr("Gözat...")).clicked() {
                    let current = self.add_log_path.clone();
                    self.pick_csv(DialogTarget::AddLog, &current);
                }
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
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .checkbox(&mut json_view, i18n::tr("JSON görünümü"))
                        .changed()
                    {
                        self.report_json = json_view;
                        self.render_report_output(&report);
                    }
                    let can_export = !self.report_output.trim().is_empty();
                    if ui
                        .add_enabled(
                            can_export,
                            egui::Button::new(i18n::tr("Raporu dışa aktar...")),
                        )
                        .clicked()
                    {
                        let ext = if self.report_json { "json" } else { "txt" };
                        let default_name = format!("{}-rapor.{ext}", report.primary.round.round_id);
                        let content = self.report_output.clone();
                        self.open_export_dialog(
                            DialogTarget::ExportBenchReport,
                            default_name,
                            content,
                        );
                    }
                });
                show_msg(ui, &self.report_file_msg);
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
                if ui.button(i18n::tr("Gözat...")).clicked() {
                    let current = self.analyze_path.clone();
                    self.pick_csv(DialogTarget::AnalyzeLog, &current);
                }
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
            if self.analyze_stats.is_some() {
                ui.horizontal_wrapped(|ui| {
                    let mut json_view = self.analyze_json;
                    if ui
                        .checkbox(&mut json_view, i18n::tr("JSON görünümü"))
                        .changed()
                    {
                        self.analyze_json = json_view;
                        self.render_analyze_output();
                    }
                    let can_export = !self.analyze_output.trim().is_empty();
                    if ui
                        .add_enabled(
                            can_export,
                            egui::Button::new(i18n::tr("Raporu dışa aktar...")),
                        )
                        .clicked()
                    {
                        let content = self.analyze_output.clone();
                        let name = analyze_export_name(&self.analyze_path, self.analyze_json);
                        self.open_export_dialog(DialogTarget::ExportAnalyzeReport, name, content);
                    }
                });
                show_msg(ui, &self.analyze_file_msg);
            }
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
        if self.session_rx.is_some() {
            return;
        }
        let sid = self.selected_session.clone();
        if sid.is_empty() {
            self.session_msg = format!("✗ {}", i18n::tr("Önce bir oturum seçin."));
            *status = self.session_msg.clone();
            return;
        }
        self.start_session_restore(sid, priv_runner, status);
    }

    /// Geri almayı arka plan iş parçacığında başlatır; `pkexec` onayı sırasında
    /// arayüz yanıt vermeye devam eder. Sonuç `poll_session` ile toplanır.
    fn start_session_restore<F>(&mut self, sid: String, runner: F, status: &mut String)
    where
        F: FnOnce(&[serde_json::Value]) -> Result<(), String> + Send + 'static,
    {
        if self.session_rx.is_some() {
            return;
        }
        self.session_confirm = false;
        self.session_msg = format!(
            "{}...",
            i18n::tr("Geri alma sürüyor (root onayı istenebilir)")
        );
        *status = self.session_msg.clone();
        let (tx, rx) = mpsc::channel();
        self.session_rx = Some(rx);
        std::thread::spawn(move || {
            let res = session::restore_session_with(&sid, runner).map_err(|e| e.to_string());
            let _ = tx.send(res);
        });
    }

    fn poll_session(&mut self, status: &mut String) {
        let mut done = None;
        let mut disconnected = false;
        if let Some(rx) = &self.session_rx {
            match rx.try_recv() {
                Ok(res) => done = Some(res),
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => disconnected = true,
            }
        }
        if let Some(res) = done {
            self.session_rx = None;
            self.session_confirm = false;
            match res {
                Ok(res) => {
                    self.session_msg = i18n::tr_with(
                        "✓ Oturum {session} geri alındı ({changes} değişiklik, {ops} işlem).",
                        &[
                            ("session", &res.session_id),
                            ("changes", &res.restored_changes.to_string()),
                            ("ops", &res.operations.to_string()),
                        ],
                    );
                    *status = self.session_msg.clone();
                    history::record(
                        "Oyunmodu geri alma",
                        &i18n::tr_with("oturum {session}", &[("session", &res.session_id)]),
                        true,
                    );
                }
                Err(e) => {
                    self.session_msg = format!("✗ {e}");
                    *status = self.session_msg.clone();
                    history::record(
                        "Oyunmodu geri alma",
                        &i18n::tr_with("oturum {session}", &[("session", &self.selected_session)]),
                        false,
                    );
                }
            }
            self.refresh_sessions();
        } else if disconnected && self.session_rx.is_some() {
            self.session_rx = None;
            self.session_confirm = false;
            self.session_msg = format!(
                "✗ {}",
                i18n::tr("Geri alma iş parçacığı sonuç göndermeden kapandı.")
            );
            *status = self.session_msg.clone();
        }
    }

    pub fn ui_sessions(&mut self, ui: &mut egui::Ui, status: &mut String) {
        if !self.sessions_loaded {
            self.refresh_sessions();
        }
        let sessions = self.sessions.clone();
        let before = self.selected_session.clone();
        let busy = self.session_rx.is_some();
        theme::card(ui, |ui| {
            theme::subheading(ui, &i18n::tr("Oturumlar (2. aşama)"));
            theme::muted(
                ui,
                &i18n::tr(
                    "Geçici değişikliklerin eski değerleri burada saklanır. Sahipsiz (stale) oturumlar çökmüş bir süreçten kalmış olabilir; geri alma root yetkisiyle eski değerleri yazar.",
                ),
            );
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(!busy, egui::Button::new(i18n::tr("Yenile")))
                    .clicked()
                {
                    self.session_msg.clear();
                    self.refresh_sessions();
                    *status = i18n::tr("Oturum listesi yenilendi");
                }
                if busy {
                    ui.spinner();
                    theme::muted(ui, &i18n::tr("Geri alma sürüyor..."));
                }
            });
            show_msg(ui, &self.session_msg);
            if sessions.is_empty() {
                theme::muted(ui, &i18n::tr("Kayıtlı oturum yok."));
            } else {
                ui.add_enabled_ui(!busy, |ui| {
                    for s in &sessions {
                        ui.horizontal_wrapped(|ui| {
                            ui.selectable_value(
                                &mut self.selected_session,
                                s.session_id.clone(),
                                &s.session_id,
                            );
                            let pid = s
                                .pid
                                .map(|p| format!("PID {p}"))
                                .unwrap_or_else(|| "PID -".to_string());
                            theme::muted(
                                ui,
                                &i18n::tr_with(
                                    "{state} · {created} · {changes} değişiklik · {pid}",
                                    &[
                                        ("state", &i18n::tr(session::effective_state_tr(s))),
                                        ("created", &s.created_at),
                                        ("changes", &s.changes.len().to_string()),
                                        ("pid", &pid),
                                    ],
                                ),
                            );
                        });
                    }
                });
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
                    ui.add_enabled(
                        !busy,
                        egui::Checkbox::new(
                            &mut confirm,
                            i18n::tr("Geri alma planını okudum; root işlemini onaylıyorum."),
                        ),
                    );
                    if ui
                        .add_enabled(
                            confirm && !busy,
                            egui::Button::new(i18n::tr("Seçili oturumu geri al (root)")),
                        )
                        .clicked()
                    {
                        restore_clicked = true;
                    }
                    if busy {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            theme::muted(
                                ui,
                                &i18n::tr("Geri alma sürüyor (root onayı istenebilir)..."),
                            );
                        });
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
        let command = match isolate::split_command_line(&self.mon_command) {
            Ok(v) if v.is_empty() => None,
            Ok(v) => Some(v),
            Err(e) => {
                self.mon_msg = format!("✗ {e}");
                *status = self.mon_msg.clone();
                return;
            }
        };
        let duration_s = if command.is_some() {
            if let Err(e) = monitor::validate_interval_ms(interval_ms) {
                self.mon_msg = format!("✗ {e}");
                *status = self.mon_msg.clone();
                return;
            }
            None
        } else {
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
            Some(duration_s)
        };
        let label = non_empty(&self.mon_label);
        let archive = self.mon_archive;
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        self.mon_cancel = Some(Arc::clone(&cancel));
        self.mon_rx = Some(rx);
        self.mon_progress = Some((0, 0.0));
        self.mon_report = None;
        self.mon_output.clear();
        self.mon_command_log.clear();
        self.mon_file_msg.clear();
        self.mon_command_active = command.is_some();
        self.mon_msg = if command.is_some() {
            format!("{}...", i18n::tr("Komut gözleniyor"))
        } else {
            format!("{}...", i18n::tr("Gözlem başladı"))
        };
        *status = self.mon_msg.clone();
        std::thread::spawn(move || {
            let interval = Duration::from_millis(interval_ms);
            if let Some(cmd) = command {
                let mut mon = Monitor::new(
                    SystemRoots::default(),
                    interval_ms,
                    label,
                    Some(cmd.clone()),
                );
                let start = Instant::now();
                let mut last_sample_t = 0.0_f64;
                let mut samples = 1usize;
                mon.sample(0.0);
                let _ = tx.send(MonitorMsg::Progress {
                    samples,
                    elapsed_s: 0.0,
                });
                let line_tx = tx.clone();
                let outcome = procrun::run_captured(
                    &cmd,
                    &cancel,
                    Some(interval),
                    move |line| {
                        let _ = line_tx.send(MonitorMsg::Output(line));
                    },
                    || {
                        let t = start.elapsed().as_secs_f64();
                        if t > last_sample_t + 1e-9 {
                            mon.sample(t);
                            last_sample_t = t;
                            samples += 1;
                            let _ = tx.send(MonitorMsg::Progress {
                                samples,
                                elapsed_s: t,
                            });
                        }
                    },
                );
                match outcome {
                    Ok(out) => {
                        let elapsed = start.elapsed().as_secs_f64();
                        if elapsed > last_sample_t + 1e-9 {
                            mon.sample(elapsed);
                        }
                        let report = mon.finish(Some(out.exit_code));
                        let _ = tx.send(MonitorMsg::Done {
                            report: Box::new(report),
                            archive,
                            cancelled: out.cancelled,
                        });
                    }
                    Err(e) => {
                        let _ = tx.send(MonitorMsg::Failed(e));
                    }
                }
                return;
            }
            let duration_s = duration_s.unwrap_or(monitor::DEFAULT_DURATION_S);
            let mut mon = Monitor::new(SystemRoots::default(), interval_ms, label, None);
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
        let command_note = report
            .command_exit_code
            .map(|code| format!(" · {}: {code}", i18n::tr("komut çıkış kodu")))
            .unwrap_or_default();
        let summary = format!(
            "{}: {} {} · {:.2} s{}{}",
            title,
            report.summary.samples,
            i18n::tr("örnek"),
            report.duration_s,
            archive_note,
            command_note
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
                MonitorMsg::Output(line) => {
                    push_log_line(&mut self.mon_command_log, line);
                }
                MonitorMsg::Done {
                    report,
                    archive,
                    cancelled,
                } => {
                    self.mon_rx = None;
                    self.mon_cancel = None;
                    self.mon_progress = None;
                    self.mon_command_active = false;
                    self.finish_monitor(*report, archive, cancelled, status);
                }
                MonitorMsg::Failed(e) => {
                    self.mon_rx = None;
                    self.mon_cancel = None;
                    self.mon_progress = None;
                    self.mon_command_active = false;
                    self.mon_msg = format!("✗ {e}");
                    *status = self.mon_msg.clone();
                }
            }
        }
        if disconnected && self.mon_rx.is_some() {
            self.mon_rx = None;
            self.mon_cancel = None;
            self.mon_progress = None;
            self.mon_command_active = false;
            self.mon_msg = format!(
                "✗ {}",
                i18n::tr("Gözlem iş parçacığı sonuç göndermeden kapandı.")
            );
            *status = self.mon_msg.clone();
        }
    }

    pub fn ui_monitor(&mut self, ui: &mut egui::Ui, status: &mut String) {
        let running = self.mon_rx.is_some();
        let command_mode = self.mon_command_active;
        let command_entered = !self.mon_command.trim().is_empty();
        let cancel_requested = self
            .mon_cancel
            .as_ref()
            .is_some_and(|c| c.load(Ordering::SeqCst));
        let report = self.mon_report.clone();
        let command_log = log_text(&self.mon_command_log);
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
                    !running && !command_mode && !command_entered,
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
                ui.label(i18n::tr("Gözlemlenecek komut (boş = süreli):"));
                ui.add_enabled(
                    !running,
                    egui::TextEdit::singleline(&mut self.mon_command)
                        .desired_width(460.0)
                        .hint_text("oyun -novid +fps_max 300"),
                );
            });
            theme::muted(
                ui,
                &i18n::tr(
                    "Komut yazılırsa süre alanı yok sayılır; gözlem komut bitince sonlanır. Komut çıktısı canlı gösterilir ve Durdur komutu sonlandırır.",
                ),
            );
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
                        let progress = if command_mode {
                            format!(
                                "{}: {} · {:.1} s ({})",
                                i18n::tr("Örnek"),
                                samples,
                                elapsed,
                                i18n::tr("komut bitince durur")
                            )
                        } else {
                            format!(
                                "{}: {} · {:.1} / {} s",
                                i18n::tr("Örnek"),
                                samples,
                                elapsed,
                                self.mon_duration_s.trim()
                            )
                        };
                        theme::muted(ui, &progress);
                    }
                }
            });
            show_msg(ui, &self.mon_msg);
            if !command_log.is_empty() {
                ui.add_space(4.0);
                ui.label(egui::RichText::new(i18n::tr("Komut çıktısı")).strong());
                text_output(ui, &command_log, 8);
            }
            if let Some(report) = report {
                ui.separator();
                let mut json_view = self.mon_json;
                ui.horizontal_wrapped(|ui| {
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
                    let can_export = !self.mon_output.trim().is_empty();
                    if ui
                        .add_enabled(
                            can_export,
                            egui::Button::new(i18n::tr("Raporu dışa aktar...")),
                        )
                        .clicked()
                    {
                        let ext = if self.mon_json { "json" } else { "txt" };
                        let content = self.mon_output.clone();
                        self.open_export_dialog(
                            DialogTarget::ExportMonitorReport,
                            format!("oyunmodu-gozlem.{ext}"),
                            content,
                        );
                    }
                });
                show_msg(ui, &self.mon_file_msg);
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
        self.iso_log.clear();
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
        if plan.argv.is_empty() {
            self.iso_msg = format!("✗ {}", i18n::tr("İzolasyon komutu boş."));
            *status = self.iso_msg.clone();
            return;
        }
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        self.iso_cancel = Some(Arc::clone(&cancel));
        self.iso_rx = Some(rx);
        self.iso_log.clear();
        self.iso_output = plan.format_text();
        self.iso_msg = format!("{}...", i18n::tr("İzole komut çalışıyor"));
        *status = self.iso_msg.clone();
        std::thread::spawn(move || {
            let line_tx = tx.clone();
            let outcome = procrun::run_captured(
                &plan.argv,
                &cancel,
                None,
                move |line| {
                    let _ = line_tx.send(IsoMsg::Output(line));
                },
                || {},
            );
            let _ = tx.send(IsoMsg::Done(outcome));
        });
    }

    fn poll_isolate(&mut self, status: &mut String) {
        let mut msgs = Vec::new();
        let mut disconnected = false;
        if let Some(rx) = &self.iso_rx {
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
                IsoMsg::Output(line) => push_log_line(&mut self.iso_log, line),
                IsoMsg::Done(res) => {
                    self.iso_rx = None;
                    self.iso_cancel = None;
                    match res {
                        Ok(out) if out.cancelled => {
                            self.iso_msg = format!(
                                "{} ({}: {}).",
                                i18n::tr("İzole komut durduruldu"),
                                i18n::tr("çıkış kodu"),
                                out.exit_code
                            );
                            *status = self.iso_msg.clone();
                            history::record(
                                "Oyunmodu izolasyon",
                                &i18n::tr_with(
                                    "durduruldu (çıkış kodu {code})",
                                    &[("code", &out.exit_code.to_string())],
                                ),
                                true,
                            );
                        }
                        Ok(out) => {
                            let code = out.exit_code;
                            self.iso_msg = format!(
                                "✓ {}: {}",
                                i18n::tr("İzole komut tamamlandı, çıkış kodu"),
                                code
                            );
                            *status = self.iso_msg.clone();
                            history::record(
                                "Oyunmodu izolasyon",
                                &i18n::tr_with("çıkış kodu {code}", &[("code", &code.to_string())]),
                                code == 0,
                            );
                        }
                        Err(e) => {
                            self.iso_msg = format!("✗ {e}");
                            *status = self.iso_msg.clone();
                            history::record("Oyunmodu izolasyon", &i18n::tr("başarısız"), false);
                        }
                    }
                }
            }
        }
        if disconnected && self.iso_rx.is_some() {
            self.iso_rx = None;
            self.iso_cancel = None;
            self.iso_msg = format!(
                "✗ {}",
                i18n::tr("İzolasyon iş parçacığı sonuç göndermeden kapandı.")
            );
            *status = self.iso_msg.clone();
        }
    }

    pub fn ui_isolation(&mut self, ui: &mut egui::Ui, status: &mut String) {
        let running = self.iso_rx.is_some();
        let cancel_requested = self
            .iso_cancel
            .as_ref()
            .is_some_and(|c| c.load(Ordering::SeqCst));
        let log = log_text(&self.iso_log);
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
                self.iso_log.clear();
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
                if ui
                    .add_enabled(
                        running && !cancel_requested,
                        egui::Button::new(i18n::tr("Durdur")),
                    )
                    .clicked()
                {
                    if let Some(cancel) = &self.iso_cancel {
                        cancel.store(true, Ordering::SeqCst);
                    }
                    self.iso_msg = format!("{}...", i18n::tr("Durduruluyor"));
                    *status = self.iso_msg.clone();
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
                        "Komut normal kullanıcı olarak çalışır; systemd-run kapsamı komut bitince kalkar. Çıktı aşağıda canlı gösterilir; Durdur komut grubunu sonlandırır.",
                    ),
                );
            }
            text_output(ui, &self.iso_output, 12);
            if !log.is_empty() {
                ui.add_space(4.0);
                ui.label(egui::RichText::new(i18n::tr("Komut çıktısı")).strong());
                text_output(ui, &log, 12);
            } else if running {
                theme::muted(ui, &i18n::tr("Komut çıktısı bekleniyor..."));
            }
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
        self.start_irq_apply_with(status, priv_runner);
    }

    /// IRQ planını arka plan iş parçacığında uygular. İsteğe bağlı komut
    /// verilmişse komut yakalanan çıktıyla çalıştırılır ve normal çıkışta,
    /// hata durumunda veya Durdur ile otomatik olarak geri alınır. Root
    /// onayı (`pkexec`) sırasında arayüz yanıt vermeye devam eder.
    fn start_irq_apply_with<F>(&mut self, status: &mut String, runner: F)
    where
        F: Fn(&[serde_json::Value]) -> Result<(), String> + Send + 'static,
    {
        if self.irq_rx.is_some() {
            return;
        }
        let Some(plan) = self.irq_plan.clone() else {
            self.irq_msg = format!("✗ {}", i18n::tr("Önce plan oluşturun."));
            *status = self.irq_msg.clone();
            return;
        };
        if plan.selected == 0 {
            self.irq_msg = format!(
                "✗ {}",
                i18n::tr("Seçili IRQ hattı yok; uygulanacak değişiklik bulunmuyor.")
            );
            *status = self.irq_msg.clone();
            return;
        }
        let command = match isolate::split_command_line(&self.irq_command) {
            Ok(v) if v.is_empty() => None,
            Ok(v) => Some(v),
            Err(e) => {
                self.irq_msg = format!("✗ {e}");
                *status = self.irq_msg.clone();
                return;
            }
        };
        let (tx, rx) = mpsc::channel();
        let cancel = command.as_ref().map(|_| Arc::new(AtomicBool::new(false)));
        self.irq_rx = Some(rx);
        self.irq_cancel = cancel.clone();
        self.irq_applying = true;
        self.irq_command_running = false;
        self.irq_restoring = false;
        self.irq_confirm = false;
        self.irq_log.clear();
        self.irq_msg = format!(
            "{}...",
            i18n::tr("IRQ değişiklikleri uygulanıyor (root onayı istenebilir)")
        );
        *status = self.irq_msg.clone();
        let owner_pid = command.as_ref().map(|_| std::process::id());
        std::thread::spawn(move || {
            let outcome =
                match irqroute::apply_plan_with(&plan, owner_pid, command.clone(), |ops| {
                    runner(ops)
                }) {
                    Ok(o) => o,
                    Err(e) => {
                        let _ = tx.send(IrqMsg::Failed(e.to_string()));
                        return;
                    }
                };
            let session_id = outcome.session.session_id.clone();
            let applied_lines = outcome.applied_lines;
            let Some(cmd) = command else {
                let _ = tx.send(IrqMsg::Done {
                    session_id,
                    applied_lines,
                    command_exit_code: None,
                    cancelled: false,
                    restored: None,
                    command_error: None,
                });
                return;
            };
            let _ = tx.send(IrqMsg::Started {
                session_id: session_id.clone(),
                applied_lines,
            });
            let cancel = cancel.expect("komut sarmalanırken iptal bayrağı bulunmalı");
            let line_tx = tx.clone();
            let run_res = procrun::run_captured(
                &cmd,
                &cancel,
                None,
                move |line| {
                    let _ = line_tx.send(IrqMsg::Output(line));
                },
                || {},
            );
            let (command_exit_code, cancelled, command_error) = match run_res {
                Ok(out) => (Some(out.exit_code), out.cancelled, None),
                Err(e) => (None, false, Some(e)),
            };
            let _ = tx.send(IrqMsg::Restoring {
                session_id: session_id.clone(),
            });
            let restored = Some(
                session::restore_session_with(&session_id, |ops| runner(ops))
                    .map(|_| ())
                    .map_err(|e| e.to_string()),
            );
            let _ = tx.send(IrqMsg::Done {
                session_id,
                applied_lines,
                command_exit_code,
                cancelled,
                restored,
                command_error,
            });
        });
    }

    fn poll_irq(&mut self, status: &mut String) {
        let mut msgs = Vec::new();
        let mut disconnected = false;
        if let Some(rx) = &self.irq_rx {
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
                IrqMsg::Started {
                    session_id,
                    applied_lines,
                } => {
                    self.irq_applying = false;
                    self.irq_command_running = true;
                    self.irq_restoring = false;
                    self.irq_msg = format!(
                        "✓ {} {} · {} {} · {}...",
                        applied_lines,
                        i18n::tr("hat uygulandı"),
                        i18n::tr("oturum"),
                        session_id,
                        i18n::tr("komut çalışıyor")
                    );
                    *status = i18n::tr_with(
                        "✓ IRQ uygulandı: oturum {session}; {command}",
                        &[
                            ("session", &session_id),
                            ("command", &i18n::tr("komut çalışıyor")),
                        ],
                    );
                    // Yeni oturum Oturumlar sekmesinde hemen seçili gelir.
                    self.selected_session = session_id;
                    self.refresh_sessions();
                }
                IrqMsg::Restoring { session_id } => {
                    self.irq_applying = false;
                    self.irq_command_running = false;
                    self.irq_restoring = true;
                    self.irq_cancel = None;
                    self.irq_msg = format!(
                        "{}: {} {}...",
                        i18n::tr("Geri alma sürüyor (root onayı istenebilir)"),
                        i18n::tr("oturum"),
                        session_id
                    );
                    *status = self.irq_msg.clone();
                    self.refresh_sessions();
                }
                IrqMsg::Output(line) => push_log_line(&mut self.irq_log, line),
                IrqMsg::Failed(e) => {
                    self.irq_rx = None;
                    self.irq_cancel = None;
                    self.irq_applying = false;
                    self.irq_command_running = false;
                    self.irq_restoring = false;
                    self.irq_confirm = false;
                    self.irq_msg = format!("✗ {e}");
                    *status = self.irq_msg.clone();
                    history::record("Oyunmodu IRQ yönlendirme", &i18n::tr("başarısız"), false);
                    self.refresh_sessions();
                }
                IrqMsg::Done {
                    session_id,
                    applied_lines,
                    command_exit_code,
                    cancelled,
                    restored,
                    command_error,
                } => {
                    self.irq_rx = None;
                    self.irq_cancel = None;
                    self.irq_applying = false;
                    self.irq_command_running = false;
                    self.irq_restoring = false;
                    self.irq_confirm = false;
                    self.selected_session = session_id.clone();
                    let session_text = format!("{} {}", i18n::tr("oturum"), session_id);
                    let (msg, ok) = match restored {
                        None => {
                            let msg = i18n::tr_with(
                                "✓ {lines} hat uygulandı | {session} | {rollback}: oyunmodu geri-al --oturum {session_id} --uygula",
                                &[
                                    ("lines", &applied_lines.to_string()),
                                    ("session", &session_text),
                                    ("rollback", &i18n::tr("Geri alma")),
                                    ("session_id", &session_id),
                                ],
                            );
                            (msg, true)
                        }
                        Some(restore_res) => {
                            let what = if let Some(err) = &command_error {
                                format!("{}: {err}", i18n::tr("Komut başlatılamadı"))
                            } else if let Some(code) = command_exit_code {
                                if cancelled {
                                    format!(
                                        "{} ({}: {})",
                                        i18n::tr("Komut durduruldu"),
                                        i18n::tr("çıkış kodu"),
                                        code
                                    )
                                } else {
                                    format!(
                                        "{} ({}: {})",
                                        i18n::tr("Komut tamamlandı"),
                                        i18n::tr("çıkış kodu"),
                                        code
                                    )
                                }
                            } else {
                                i18n::tr("Komut tamamlandı")
                            };
                            match restore_res {
                                Ok(()) => {
                                    let clean = command_error.is_none();
                                    let msg = format!(
                                        "{} {what} · {session_text} · {}",
                                        if clean { "✓" } else { "✗" },
                                        i18n::tr("geri alındı")
                                    );
                                    (
                                        msg,
                                        clean && !cancelled && command_exit_code.unwrap_or(0) == 0,
                                    )
                                }
                                Err(e) => {
                                    let msg = i18n::tr_with(
                                        "✗ {what} · {session} · {error}: {rollback}: oyunmodu geri-al --oturum {session_id} --uygula",
                                        &[
                                            ("what", &what),
                                            ("session", &session_text),
                                            ("error", &e),
                                            ("rollback", &i18n::tr("Geri alma")),
                                            ("session_id", &session_id),
                                        ],
                                    );
                                    (msg, false)
                                }
                            }
                        }
                    };
                    self.irq_msg = msg;
                    *status = self.irq_msg.clone();
                    let mut detail = i18n::tr_with(
                        "oturum {session_id}, {lines} hat",
                        &[
                            ("session_id", &session_id),
                            ("lines", &applied_lines.to_string()),
                        ],
                    );
                    if let Some(c) = command_exit_code {
                        detail.push_str(&i18n::tr_with(
                            ", çıkış kodu {code}",
                            &[("code", &c.to_string())],
                        ));
                    }
                    history::record("Oyunmodu IRQ yönlendirme", &detail, ok);
                    self.refresh_sessions();
                }
            }
        }
        if disconnected && self.irq_rx.is_some() {
            self.irq_rx = None;
            self.irq_cancel = None;
            self.irq_applying = false;
            self.irq_command_running = false;
            self.irq_restoring = false;
            self.irq_confirm = false;
            self.irq_msg = format!(
                "✗ {}",
                i18n::tr("IRQ iş parçacığı sonuç göndermeden kapandı.")
            );
            *status = self.irq_msg.clone();
            self.refresh_sessions();
        }
    }

    pub fn ui_irq(&mut self, ui: &mut egui::Ui, status: &mut String) {
        let busy = self.irq_rx.is_some();
        let applying = self.irq_applying;
        let command_running = self.irq_command_running;
        let restoring = self.irq_restoring;
        let cancel_requested = self
            .irq_cancel
            .as_ref()
            .is_some_and(|c| c.load(Ordering::SeqCst));
        let log = log_text(&self.irq_log);
        let mut plan_changed = false;
        theme::card(ui, |ui| {
            theme::subheading(ui, &i18n::tr("IRQ Yönlendirme (6. aşama)"));
            theme::muted(
                ui,
                &i18n::tr(
                    "Plan salt okunurdur. Uygulama yalnızca açık onayla ve root yardımcısı üzerinden /proc/irq/<N>/smp_affinity_list dosyalarına yazılır; kalıcı ayar yapılmaz.",
                ),
            );
            ui.add_enabled_ui(!busy, |ui| {
                ui.horizontal(|ui| {
                    ui.label(i18n::tr("Hedef CPU listesi (ör. 8-11):"));
                    plan_changed |= ui.text_edit_singleline(&mut self.irq_target).changed();
                });
                ui.horizontal(|ui| {
                    ui.label(i18n::tr("Seçim:"));
                    plan_changed |= ui
                        .radio_value(
                            &mut self.irq_mode,
                            IrqMode::Gpu,
                            i18n::tr("GPU IRQ hatları"),
                        )
                        .changed();
                    plan_changed |= ui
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
                        plan_changed |= ui.text_edit_singleline(&mut self.irq_irqs).changed();
                    });
                }
                plan_changed |= ui
                    .checkbox(
                        &mut self.irq_allow_shared,
                        i18n::tr("Paylaşımlı hatları da dahil et (diğer aygıtları etkileyebilir)"),
                    )
                    .changed();
            });
            if plan_changed {
                self.irq_plan = None;
                self.irq_confirm = false;
                self.irq_output.clear();
                self.irq_log.clear();
                self.irq_msg.clear();
            }
            if ui
                .add_enabled(!busy, egui::Button::new(i18n::tr("Plan oluştur")))
                .clicked()
            {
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
            let mut stop_clicked = false;
            theme::card(ui, |ui| {
                theme::subheading(ui, &i18n::tr("Uygulama (root)"));
                if plan.selected == 0 {
                    theme::warn(
                        ui,
                        &i18n::tr("Seçili IRQ hattı yok; uygulanacak değişiklik bulunmuyor."),
                    );
                    return;
                }
                let has_command = !self.irq_command.trim().is_empty();
                ui.horizontal(|ui| {
                    ui.label(i18n::tr(
                        "Sarmalanacak komut (isteğe bağlı; boş = elle geri al):",
                    ));
                    if ui
                        .add_enabled(
                            !busy,
                            egui::TextEdit::singleline(&mut self.irq_command)
                                .desired_width(460.0)
                                .hint_text("cs2 -novid +fps_max 300"),
                        )
                        .changed()
                    {
                        confirm = false;
                        self.irq_confirm = false;
                    }
                });
                if has_command {
                    theme::muted(
                        ui,
                        &i18n::tr(
                            "Komut verilirse IRQ değişiklikleri komut boyunca geçerli olur; komut normal çıkışta, hata durumunda veya Durdur ile otomatik geri alınır. Komut çıktısı aşağıda canlı gösterilir.",
                        ),
                    );
                    theme::warn(
                        ui,
                        &i18n::tr(
                            "Dikkat: Uygulama root yetkisiyle /proc/irq/<N>/smp_affinity_list dosyalarını geçici olarak değiştirir. Eski CPU listeleri oturum kaydına yazılır; kalıcı ayar yapılmaz. Komut çalışırken değişiklikler etkindir; çıkışta otomatik geri alınır. Root onayı için pkexec istenebilir.",
                        ),
                    );
                } else {
                    theme::warn(
                        ui,
                        &i18n::tr(
                            "Dikkat: Uygulama root yetkisiyle /proc/irq/<N>/smp_affinity_list dosyalarını geçici olarak değiştirir. Eski CPU listeleri oturum kaydına yazılır; kalıcı ayar yapılmaz. Komut sarmalanmadığı için değişiklikler siz geri alana kadar etkin kalır. Geri alma: Oturumlar sekmesi veya `oyunmodu geri-al --oturum <ID> --uygula`.",
                        ),
                    );
                }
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
                ui.add_enabled(
                    !busy,
                    egui::Checkbox::new(
                        &mut confirm,
                        i18n::tr("Planı ve geri alma adımını okudum; root işlemini onaylıyorum."),
                    ),
                );
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            confirm && !busy,
                            egui::Button::new(i18n::tr("IRQ değişikliklerini uygula (root)")),
                        )
                        .clicked()
                    {
                        apply_clicked = true;
                    }
                    if ui
                        .add_enabled(
                            command_running && !cancel_requested,
                            egui::Button::new(i18n::tr("Durdur ve geri al")),
                        )
                        .clicked()
                    {
                        stop_clicked = true;
                    }
                    if busy {
                        ui.spinner();
                        let text = if applying {
                            i18n::tr("IRQ değişiklikleri uygulanıyor (root onayı istenebilir)...")
                        } else if command_running {
                            i18n::tr("Komut çalışıyor; çıkışta otomatik geri alınacak...")
                        } else if restoring {
                            i18n::tr("Geri alma sürüyor (root onayı istenebilir)...")
                        } else {
                            i18n::tr("IRQ işlemi sürüyor...")
                        };
                        theme::muted(ui, &text);
                    }
                });
                if !log.is_empty() {
                    ui.add_space(4.0);
                    ui.label(egui::RichText::new(i18n::tr("Komut çıktısı")).strong());
                    text_output(ui, &log, 12);
                } else if command_running {
                    theme::muted(ui, &i18n::tr("Komut çıktısı bekleniyor..."));
                }
            });
            self.irq_confirm = confirm;
            if apply_clicked {
                self.apply_irq_plan(status);
                self.irq_confirm = false;
            }
            if stop_clicked {
                if let Some(cancel) = &self.irq_cancel {
                    cancel.store(true, Ordering::SeqCst);
                }
                self.irq_msg = format!(
                    "{}... ({})",
                    i18n::tr("Durduruluyor"),
                    i18n::tr("komut sonlandırılıp değişiklikler geri alınacak")
                );
                *status = self.irq_msg.clone();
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

fn push_log_line(lines: &mut VecDeque<String>, line: String) {
    let line = if line.chars().count() > MAX_LOG_LINE_CHARS {
        let mut truncated: String = line.chars().take(MAX_LOG_LINE_CHARS).collect();
        truncated.push('…');
        truncated
    } else {
        line
    };
    if lines.len() >= MAX_LOG_LINES {
        lines.pop_front();
    }
    lines.push_back(line);
}

fn log_text(lines: &VecDeque<String>) -> String {
    lines.iter().cloned().collect::<Vec<_>>().join("\n")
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

/// Tek log analizi dışa aktarımı için güvenli varsayılan dosya adı.
fn analyze_export_name(path: &str, json: bool) -> String {
    let raw = PathBuf::from(path.trim());
    let stem = raw
        .file_stem()
        .and_then(|s| s.to_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("mangohud");
    let ext = if json { "json" } else { "txt" };
    format!("{stem}-analiz.{ext}")
}

fn parse_f64_or(raw: &str, default: f64, name: &str) -> Result<f64, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(default);
    }
    trimmed.parse::<f64>().map_err(|_| {
        i18n::tr_with(
            "{name} sayı değil: '{value}'",
            &[("name", name), ("value", trimmed)],
        )
    })
}

fn parse_opt_f64(raw: &str, name: &str) -> Result<Option<f64>, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    trimmed.parse::<f64>().map(Some).map_err(|_| {
        i18n::tr_with(
            "{name} sayı değil: '{value}'",
            &[("name", name), ("value", trimmed)],
        )
    })
}

fn parse_opt_u32(raw: &str, name: &str) -> Result<Option<u32>, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    trimmed.parse::<u32>().map(Some).map_err(|_| {
        i18n::tr_with(
            "{name} pozitif tam sayı değil: '{value}'",
            &[("name", name), ("value", trimmed)],
        )
    })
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
            .map_err(|_| i18n::tr_with("Geçersiz IRQ numarası: '{part}'", &[("part", part)]))?;
        if n == 0 || n > 65_535 {
            return Err(i18n::tr_with(
                "IRQ numarası 1-65535 aralığında olmalı: {n}",
                &[("n", &n.to_string())],
            ));
        }
        out.push(n);
    }
    if out.is_empty() {
        return Err(i18n::tr("En az bir IRQ numarası girin."));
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
        return Err(i18n::tr_with(
            "işlem #{n} başarısız: {message}",
            &[
                ("n", &(idx + 1).to_string()),
                ("message", &i18n::tr(message)),
            ],
        ));
    }
    Err(i18n::tr_with(
        "ayrıcalıklı yardımcı başarısız (çıkış kodu {code})",
        &[("code", &res.code.to_string())],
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

    fn test_env(label: &str) -> (PathBuf, crate::core::paths::EnvGuard) {
        let dir = std::env::temp_dir().join(format!(
            "abrek-oyunmodu-panels-{}-{}-{}",
            std::process::id(),
            label,
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let state_dir = dir.join("state");
        let env = crate::core::paths::EnvGuard::set(&[
            ("ABREK_STATE_DIR", state_dir.to_string_lossy().to_string()),
            (
                "ABREK_CONFIG_DIR",
                dir.join("config").to_string_lossy().to_string(),
            ),
        ]);
        (dir, env)
    }

    fn wait_idle(panels: &mut OyunmoduPanels, status: &mut String, timeout: Duration) {
        let deadline = Instant::now() + timeout;
        while panels.is_busy() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
            panels.poll(status);
        }
        assert!(
            !panels.is_busy(),
            "arka plan işi zamanında bitmedi: irq={} iso={} mon={} sess={}",
            panels.irq_msg,
            panels.iso_msg,
            panels.mon_msg,
            panels.session_msg
        );
    }

    fn fixture_change() -> session::SessionChange {
        session::SessionChange::IrqAffinity {
            irq: 99,
            labels: "fixture".to_string(),
            old_cpus: "0".to_string(),
            new_cpus: "1".to_string(),
        }
    }

    fn fixture_irq_plan() -> IrqPlan {
        IrqPlan {
            target_cpus: vec![2, 3],
            target_list: "2-3".to_string(),
            lines: vec![irqroute::IrqLinePlan {
                irq: 16,
                labels: "vmwgfx".to_string(),
                kinds: Vec::new(),
                shared: false,
                old_cpus: "0-1".to_string(),
                new_cpus: "2-3".to_string(),
                selected: true,
                reason: None,
            }],
            selected: 1,
            warnings: Vec::new(),
        }
    }

    fn fixture_isolation_plan(argv: &[&str]) -> IsolationPlan {
        IsolationPlan {
            stage: 5,
            game_cpus: vec![0],
            game_list: "0".to_string(),
            housekeeping_cpus: vec![1],
            housekeeping_list: "1".to_string(),
            unit_name: "abrek-test.scope".to_string(),
            argv: argv.iter().map(|s| s.to_string()).collect(),
            cgroup_v2: true,
            cpuset_controller: true,
            systemd_run: Some("systemd-run".to_string()),
            systemd_version: Some(250),
            applicable: true,
            warnings: Vec::new(),
            notes: Vec::new(),
        }
    }

    #[test]
    fn async_session_restore_runs_in_background_with_fake_runner() {
        let _lock = crate::core::paths::TEST_ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let (dir, env) = test_env("sess-async");
        let sess = session::create_session(
            Some(std::process::id()),
            Some(vec!["true".to_string()]),
            vec![fixture_change()],
            vec!["async restore test".to_string()],
        )
        .unwrap();
        let mut panels = OyunmoduPanels::new();
        panels.refresh_sessions();
        panels.selected_session = sess.session_id.clone();
        let mut status = String::new();
        let calls = Arc::new(std::sync::Mutex::new(Vec::<Vec<serde_json::Value>>::new()));
        let calls_thread = Arc::clone(&calls);
        panels.start_session_restore(
            sess.session_id.clone(),
            move |ops| {
                std::thread::sleep(Duration::from_millis(60));
                calls_thread.lock().unwrap().push(ops.to_vec());
                Ok(())
            },
            &mut status,
        );
        // Başlatma çağrısı beklemeden döner; kök işlem arka planda sürer.
        assert!(panels.session_rx.is_some());
        assert!(panels.is_busy());
        wait_idle(&mut panels, &mut status, Duration::from_secs(5));
        assert!(
            panels.session_msg.contains("geri alındı"),
            "mesaj: {}",
            panels.session_msg
        );
        let calls = calls.lock().unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0][0]["op"], "irq_affinity");
        assert_eq!(calls[0][0]["cpus"], "0");
        let saved = session::list_sessions().unwrap();
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].status, SessionStatus::Restored);
        drop(calls);
        drop(env);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn monitor_wrapped_command_captures_output_and_exit_code() {
        let _lock = crate::core::paths::TEST_ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let (dir, env) = test_env("mon-cmd");
        let mut panels = OyunmoduPanels::new();
        let mut status = String::new();
        panels.mon_interval_ms = "50".to_string();
        // Komut modunda süre alanı yok sayılır; geçersiz olsa bile hata olmamalı.
        panels.mon_duration_s = "bozuk".to_string();
        panels.mon_command = "/bin/sh -c 'echo mon-cikti; exit 5'".to_string();
        panels.mon_archive = false;
        panels.start_monitor(&mut status);
        assert!(panels.is_busy());
        assert!(panels.mon_command_active);
        assert!(panels.blocks_close());
        wait_idle(&mut panels, &mut status, Duration::from_secs(8));
        let report = panels.mon_report.as_ref().expect("komut gözlem raporu yok");
        assert_eq!(
            report.command.as_deref(),
            Some(
                [
                    "/bin/sh".to_string(),
                    "-c".to_string(),
                    "echo mon-cikti; exit 5".to_string()
                ]
                .as_slice()
            )
        );
        assert_eq!(report.command_exit_code, Some(5));
        assert!(!panels.mon_command_active);
        assert!(!panels.blocks_close());
        assert!(log_text(&panels.mon_command_log).contains("mon-cikti"));
        assert!(
            panels.mon_msg.contains("Komut tamamlandı") || panels.mon_msg.contains("5"),
            "mesaj: {}",
            panels.mon_msg
        );
        drop(env);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn isolate_panel_streams_output_and_cancel_terminates_group() {
        let _lock = crate::core::paths::TEST_ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let (dir, env) = test_env("iso-live");
        let mut panels = OyunmoduPanels::new();
        let mut status = String::new();

        panels.iso_plan = Some(fixture_isolation_plan(&[
            "/bin/sh",
            "-c",
            "echo izole-cikti; echo hata >&2; exit 3",
        ]));
        panels.run_isolation(&mut status);
        assert!(panels.is_busy());
        assert!(panels.blocks_close());
        wait_idle(&mut panels, &mut status, Duration::from_secs(5));
        let log = log_text(&panels.iso_log);
        assert!(log.contains("izole-cikti"), "log: {log}");
        assert!(log.contains("hata"), "log: {log}");
        assert!(panels.iso_msg.contains('3'), "mesaj: {}", panels.iso_msg);
        assert!(!panels.blocks_close());
        assert!(panels.iso_cancel.is_none());

        panels.iso_plan = Some(fixture_isolation_plan(&[
            "/bin/sh",
            "-c",
            "echo basladi; exec sleep 30",
        ]));
        let start = Instant::now();
        panels.run_isolation(&mut status);
        let deadline = Instant::now() + Duration::from_secs(3);
        while !log_text(&panels.iso_log).contains("basladi") && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
            panels.poll(&mut status);
        }
        assert!(
            log_text(&panels.iso_log).contains("basladi"),
            "komut çıktısı gelmedi: {}",
            panels.iso_msg
        );
        // Kapatma isteği de aynı iptal yolunu kullanır.
        assert!(panels.blocks_close());
        panels.request_stop_for_close(&mut status);
        assert!(panels
            .iso_cancel
            .as_ref()
            .is_some_and(|c| c.load(Ordering::SeqCst)));
        wait_idle(&mut panels, &mut status, Duration::from_secs(5));
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "iptal çok yavaş: {:?}",
            start.elapsed()
        );
        assert!(
            panels.iso_msg.contains("durduruldu"),
            "mesaj: {}",
            panels.iso_msg
        );
        assert!(!panels.blocks_close());
        drop(env);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn irq_wrapped_command_runs_in_background_and_auto_restores() {
        let _lock = crate::core::paths::TEST_ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let (dir, env) = test_env("irq-cmd");
        let mut panels = OyunmoduPanels::new();
        let mut status = String::new();
        panels.irq_plan = Some(fixture_irq_plan());
        panels.irq_command = "/bin/sh -c 'echo irq-cikti; exit 4'".to_string();
        let calls = Arc::new(std::sync::Mutex::new(Vec::<Vec<serde_json::Value>>::new()));
        let calls_thread = Arc::clone(&calls);
        panels.start_irq_apply_with(&mut status, move |ops| {
            calls_thread.lock().unwrap().push(ops.to_vec());
            Ok(())
        });
        assert!(panels.is_busy());
        assert!(panels.blocks_close());
        wait_idle(&mut panels, &mut status, Duration::from_secs(10));
        let log = log_text(&panels.irq_log);
        assert!(log.contains("irq-cikti"), "log: {log}");
        assert!(
            panels.irq_msg.contains("Komut tamamlandı") && panels.irq_msg.contains("geri alındı"),
            "mesaj: {}",
            panels.irq_msg
        );
        assert!(!panels.irq_command_running);
        assert!(!panels.irq_restoring);
        let calls = calls.lock().unwrap();
        assert_eq!(calls.len(), 2, "çağrılar: {calls:?}");
        assert_eq!(calls[0][0]["op"], "irq_affinity");
        assert_eq!(calls[0][0]["cpus"], "2-3");
        assert_eq!(calls[1][0]["op"], "irq_affinity");
        assert_eq!(calls[1][0]["cpus"], "0-1");
        drop(calls);
        let sessions = session::list_sessions().unwrap();
        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0].status, SessionStatus::Restored);
        assert_eq!(panels.selected_session, sessions[0].session_id);
        assert!(!panels.blocks_close());
        drop(env);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn irq_wrapped_command_cancel_restores_session() {
        let _lock = crate::core::paths::TEST_ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let (dir, env) = test_env("irq-cancel");
        let mut panels = OyunmoduPanels::new();
        let mut status = String::new();
        panels.irq_plan = Some(fixture_irq_plan());
        panels.irq_command = "/bin/sh -c 'echo basladi; exec sleep 30'".to_string();
        let calls = Arc::new(std::sync::Mutex::new(Vec::<Vec<serde_json::Value>>::new()));
        let calls_thread = Arc::clone(&calls);
        panels.start_irq_apply_with(&mut status, move |ops| {
            calls_thread.lock().unwrap().push(ops.to_vec());
            Ok(())
        });
        let start = Instant::now();
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline {
            panels.poll(&mut status);
            if panels.irq_command_running && log_text(&panels.irq_log).contains("basladi") {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(
            panels.irq_command_running,
            "komut başlamadı: {}",
            panels.irq_msg
        );
        let cancel = panels
            .irq_cancel
            .clone()
            .expect("çalışan komut için iptal bayrağı yok");
        cancel.store(true, Ordering::SeqCst);
        wait_idle(&mut panels, &mut status, Duration::from_secs(5));
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "durdurma çok yavaş: {:?}",
            start.elapsed()
        );
        assert!(
            panels.irq_msg.contains("Komut durduruldu") && panels.irq_msg.contains("geri alındı"),
            "mesaj: {}",
            panels.irq_msg
        );
        let calls = calls.lock().unwrap();
        assert_eq!(calls.len(), 2, "çağrılar: {calls:?}");
        assert_eq!(calls[0][0]["cpus"], "2-3");
        assert_eq!(calls[1][0]["cpus"], "0-1");
        drop(calls);
        let sessions = session::list_sessions().unwrap();
        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0].status, SessionStatus::Restored);
        drop(env);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn close_during_irq_wrapped_apply_requests_cancel_even_before_command_starts() {
        let mut panels = OyunmoduPanels::new();
        let cancel = Arc::new(AtomicBool::new(false));
        panels.irq_rx = Some(mpsc::channel().1);
        panels.irq_cancel = Some(Arc::clone(&cancel));
        panels.irq_applying = true;
        assert!(panels.blocks_close());
        let mut status = String::new();
        panels.request_stop_for_close(&mut status);
        assert!(cancel.load(Ordering::SeqCst));
        assert!(status.contains("durduruluyor"), "durum: {status}");
    }

    #[test]
    fn discovery_export_dialog_opens_and_renders_headless() {
        let mut panels = OyunmoduPanels::new();
        panels.open_discovery_export(
            "sistem-analizi.json".to_string(),
            "{\"schema_version\":1}".to_string(),
        );
        assert!(panels.file_dialog.is_open());
        let ctx = egui::Context::default();
        let mut status = String::new();
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            panels.show_file_dialog(ctx, &mut status);
        });
        assert!(panels.file_dialog.is_open());
    }

    #[test]
    fn export_dialog_opens_and_renders_headless() {
        let mut panels = OyunmoduPanels::new();
        panels.open_export_dialog(
            DialogTarget::ExportBenchReport,
            "tur-rapor.json".to_string(),
            "{\"a\":1}".to_string(),
        );
        assert!(panels.file_dialog.is_open());
        let ctx = egui::Context::default();
        let mut status = String::new();
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            panels.show_file_dialog(ctx, &mut status);
        });
        assert!(panels.file_dialog.is_open());
    }

    #[test]
    fn analyze_export_builds_text_and_json_views() {
        assert_eq!(
            analyze_export_name("/tmp/loglar/mangohud-2027.csv", false),
            "mangohud-2027-analiz.txt"
        );
        assert_eq!(analyze_export_name("", true), "mangohud-analiz.json");
        let mut panels = OyunmoduPanels::new();
        let stats = LogStats {
            source: "örnek.csv".to_string(),
            samples: 12,
            ..Default::default()
        };
        panels.analyze_stats = Some(stats);
        panels.analyze_json = false;
        panels.render_analyze_output();
        assert!(panels.analyze_output.contains("Örnek: 12"));
        panels.analyze_json = true;
        panels.render_analyze_output();
        let parsed: serde_json::Value =
            serde_json::from_str(&panels.analyze_output).expect("geçerli JSON");
        assert_eq!(parsed["samples"], 12);
        panels.open_export_dialog(
            DialogTarget::ExportAnalyzeReport,
            analyze_export_name("log.csv", true),
            panels.analyze_output.clone(),
        );
        assert!(panels.file_dialog.is_open());
    }
}
