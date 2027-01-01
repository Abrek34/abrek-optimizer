//! `oyunmodu` — ölçüm tabanlı oyun performansı yardımcısı CLI'si.
//!
//! Aşama 0 (`kesif`): sistemi değiştirmeden topoloji, GPU/IRQ, cgroup, sched_ext,
//! GameMode ve araç envanterini raporlar.
//! Aşama 1 (`analiz`, `kiyasla`): MangoHud CSV'lerini arşivler, istatistiksel
//! kıyaslama yapar ve nihai iddia için ayrı doğrulama turu ister.
//! Aşama 2 (`oturum`, `geri-al`): geçici değişiklik oturumlarını kaydeder,
//! sahipsiz oturumları gösterir ve eski değerlere geri alır.
//! Aşama 4 (`olc`): salt okunur CPU/PSI/bellek/IRQ/frekans/sıcaklık gözlemi.
//! Aşama 5 (`run`): komutu geçici `systemd-run --user --scope` cpuset'inde çalıştırır.
//! Aşama 6 (`irq`): IRQ CPU yönlendirme planı ve geçici uygulaması.

use clap::{Args, Parser, Subcommand};
use std::path::PathBuf;
use std::process::{Command as ProcessCommand, ExitCode};
use std::sync::Arc;
use std::time::{Duration, Instant};

use abrek_optimizer::core::privops;
use abrek_optimizer::oyunmodu::bench::{self, NewRound, Phase};
use abrek_optimizer::oyunmodu::discover::{DiscoveryReport, SystemRoots};
use abrek_optimizer::oyunmodu::irqroute::{self, IrqSelection};
use abrek_optimizer::oyunmodu::isolate::{self, CpuChoice};
use abrek_optimizer::oyunmodu::monitor::{self, Monitor, MonitorReport};
use abrek_optimizer::oyunmodu::session::{self, SessionStatus};
use abrek_optimizer::oyunmodu::topology;
use abrek_optimizer::oyunmodu::watchdog::{self, RestoreOnce};

#[derive(Parser, Debug)]
#[command(
    name = "oyunmodu",
    version,
    about = "Ölçüm tabanlı oyun performansı yardımcısı (Abrek Optimizer)",
    long_about = "Oyun performansını ölçen, yalnızca kanıtlanmış ayarları uygulayan ve her değişikliği geri alabilen komut satırı aracı. 0-6. aşamalar hazırdır: keşif, kıyaslama, oturum/geri alma, gözlem (olc), CPU izolasyonu (run) ve geçici IRQ yönlendirme."
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand, Debug)]
enum Command {
    /// 0. aşama: sistemi değiştirmeden keşif raporu üretir (salt okunur)
    #[command(alias = "discover", alias = "report")]
    Kesif {
        /// Makine okunur JSON çıktısı
        #[arg(long)]
        json: bool,
    },
    /// 1. aşama: tek MangoHud CSV logunu analiz eder (salt okunur)
    #[command(alias = "analyze")]
    Analiz {
        /// MangoHud CSV log dosyası
        log: PathBuf,
        /// Baştan atılacak ısınma süresi (saniye; elapsed sütunu gerekir)
        #[arg(long, default_value_t = 0.0)]
        isinma: f64,
        /// MangoHud log_interval ayarı (ms): 0 = kare modu, >0 = zaman modu
        #[arg(long, default_value_t = 0.0)]
        log_araligi_ms: f64,
        /// Makine okunur JSON çıktısı
        #[arg(long)]
        json: bool,
    },
    /// 1. aşama: turlu kıyaslama (arşiv, rapor, doğrulama turu)
    #[command(alias = "compare")]
    Kiyasla {
        #[command(subcommand)]
        action: KiyaslaAction,
    },
    /// 2. aşama: geçici değişiklik oturumlarını listeler veya gösterir
    #[command(alias = "sessions")]
    Oturum {
        #[command(subcommand)]
        action: OturumAction,
    },
    /// 2. aşama: etkin/sahipsiz oturumu eski değerlerine geri alır
    #[command(name = "geri-al", alias = "rollback")]
    GeriAl {
        /// Oturum kimliği
        #[arg(long)]
        oturum: String,
        /// Root geri alma işlemini gerçekten uygula (yoksa yalnızca plan)
        #[arg(long)]
        uygula: bool,
        /// Makine okunur JSON çıktısı
        #[arg(long)]
        json: bool,
    },
    /// 4. aşama: salt okunur çalışma zamanı gözlemi (CPU/PSI/IRQ/frekans/sıcaklık)
    #[command(alias = "monitor")]
    Olc {
        /// Gözlem süresi (saniye; komut verilmediğinde kullanılır, varsayılan 10)
        #[arg(long)]
        sure: Option<f64>,
        /// Örnekleme aralığı (ms)
        #[arg(long, default_value_t = monitor::DEFAULT_INTERVAL_MS)]
        aralik_ms: u64,
        /// Makine okunur JSON çıktısı (komut çıktısı stderr'e yönlenir)
        #[arg(long)]
        json: bool,
        /// Raporu $ABREK_STATE_DIR/oyunmodu/monitor/ altına kaydet
        #[arg(long)]
        kaydet: bool,
        /// Rapora eklenecek serbest etiket
        #[arg(long)]
        etiket: Option<String>,
        /// Gözlenecek komut (isteğe bağlı; `--` sonrasında)
        #[arg(last = true, allow_hyphen_values = true)]
        komut: Vec<String>,
    },
    /// 5. aşama: komutu geçici systemd kapsamında cpuset'e izole eder
    #[command(alias = "ayir")]
    Run {
        /// Oyun için CPU listesi (ör. 0-3,8); verilmezse topolojiden otomatik seçilir
        #[arg(long)]
        cpular: Option<String>,
        /// Yalnızca planı göster, komutu çalıştırma
        #[arg(long)]
        plan: bool,
        /// Planı makine okunur JSON olarak yazdır (yalnızca --plan ile)
        #[arg(long)]
        json: bool,
        /// Çalıştırılacak komut (`--` sonrasında)
        #[arg(last = true, allow_hyphen_values = true, required = true)]
        komut: Vec<String>,
    },
    /// 6. aşama: IRQ CPU yönlendirme planı ve geçici uygulaması
    Irq {
        #[command(subcommand)]
        action: IrqAction,
    },
}

#[derive(Subcommand, Debug)]
enum KiyaslaAction {
    /// Yeni bir kıyaslama turu başlatır (meta veri arşivi)
    Baslat {
        /// Tur adı (ASCII harf, rakam, -, _, .; en fazla 80 karakter)
        #[arg(long)]
        ad: String,
        /// Oyun adı (ör. cs2)
        #[arg(long)]
        oyun: String,
        /// Steam AppID (varsa)
        #[arg(long)]
        appid: Option<u32>,
        /// Sabit sahne açıklaması (ör. awp_map bot maçı)
        #[arg(long)]
        sahne: String,
        /// Değişen ayarların açıklaması (hash otomatik hesaplanır)
        #[arg(long)]
        ayarlar: String,
        /// Çözünürlük (ör. 1920x1080)
        #[arg(long)]
        cozunurluk: Option<String>,
        /// Ek sürüm bilgisi; birden çok kez verilebilir (ör. --surum surucu=nvidia-580)
        #[arg(long = "surum")]
        surumler: Vec<String>,
        /// MangoHud log_interval ayarı (ms): 0 = kare modu, >0 = zaman modu
        #[arg(long, default_value_t = 0.0)]
        log_araligi_ms: f64,
        /// MangoHud log_duration ayarı (saniye; yalnızca meta veri)
        #[arg(long)]
        log_suresi_s: Option<f64>,
        /// Baştan atılacak ısınma süresi (saniye; elapsed sütunu gerekir)
        #[arg(long, default_value_t = 0.0)]
        isinma: f64,
        /// Önceden ilan edilen anlamlılık eşiği (yüzde)
        #[arg(long, default_value_t = bench::DEFAULT_MIN_EFFECT_PCT)]
        esik: f64,
        /// Serbest not
        #[arg(long)]
        not: Option<String>,
    },
    /// Tura bir MangoHud CSV koşusu ekler (ham log + meta arşivlenir)
    Ekle {
        /// Tur adı
        #[arg(long)]
        tur: String,
        /// Faz: baseline/temel veya candidate/aday
        #[arg(long, value_parser = parse_phase, value_name = "FAZ")]
        faz: Phase,
        /// MangoHud CSV log dosyası
        #[arg(long)]
        log: PathBuf,
    },
    /// Turu analiz eder; istenirse ayrı doğrulama turuyla karşılaştırır
    Rapor {
        /// Birincil tur adı
        #[arg(long)]
        tur: String,
        /// Ayrı doğrulama turu adı (baseline yeniden ölçülmüş olmalı)
        #[arg(long)]
        dogrulama: Option<String>,
        /// Makine okunur JSON çıktısı
        #[arg(long)]
        json: bool,
    },
    /// Kayıtlı turları listeler
    Listele,
}

#[derive(Subcommand, Debug)]
enum OturumAction {
    /// Kayıtlı oturumları listeler
    #[command(alias = "ls")]
    Listele {
        /// Makine okunur JSON çıktısı
        #[arg(long)]
        json: bool,
    },
    /// Tek oturumun ayrıntılarını gösterir
    #[command(alias = "show")]
    Goster {
        /// Oturum kimliği
        #[arg(long)]
        oturum: String,
        /// Makine okunur JSON çıktısı
        #[arg(long)]
        json: bool,
    },
}

#[derive(Args, Debug, Clone)]
struct IrqSelectionArgs {
    /// IRQ hatlarının taşınacağı hedef CPU'lar (ör. 8-11)
    #[arg(long)]
    cpular: String,
    /// GPU IRQ hatlarını seç (--hat verilmezse varsayılan)
    #[arg(long)]
    gpu: bool,
    /// Açıkça seçilecek IRQ numarası; birden çok kez verilebilir
    #[arg(long = "hat", value_name = "IRQ")]
    hatlar: Vec<u32>,
    /// Paylaşımlı IRQ hatlarını da plana dahil et
    #[arg(long)]
    paylasimli: bool,
}

#[derive(Subcommand, Debug)]
enum IrqAction {
    /// IRQ CPU yönlendirme planını üretir (salt okunur)
    Planla {
        #[command(flatten)]
        selection: IrqSelectionArgs,
        /// Makine okunur JSON çıktısı
        #[arg(long)]
        json: bool,
    },
    /// Planı geçici olarak uygular; isteğe bağlı komutla ve otomatik geri almayla
    Uygula {
        #[command(flatten)]
        selection: IrqSelectionArgs,
        /// Root işlemini gerçekten uygula (privhelper irq_affinity; yoksa yalnızca plan)
        #[arg(long)]
        uygula: bool,
        /// Makine okunur JSON çıktısı
        #[arg(long)]
        json: bool,
        /// Uygulama süresince çalıştırılacak komut; çıkışta değişiklikler otomatik geri alınır
        #[arg(last = true, allow_hyphen_values = true)]
        komut: Vec<String>,
    },
}

fn parse_phase(raw: &str) -> Result<Phase, String> {
    Phase::parse(raw).ok_or_else(|| {
        format!("Geçersiz faz '{raw}'; baseline/temel veya candidate/aday kullanın.")
    })
}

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

fn exit_code_from_status(status: std::process::ExitStatus) -> i32 {
    use std::os::unix::process::ExitStatusExt;
    status
        .code()
        .unwrap_or_else(|| 128 + status.signal().unwrap_or(0))
}

fn run(cli: Cli) -> Result<u8, String> {
    match cli.command {
        Command::Kesif { json } => {
            let report = DiscoveryReport::collect();
            if json {
                println!("{}", report.to_json_pretty());
            } else {
                print!("{}", report.format_text());
            }
            Ok(0)
        }
        Command::Analiz {
            log,
            isinma,
            log_araligi_ms,
            json,
        } => {
            let stats =
                bench::analyze_file(&log, isinma, log_araligi_ms).map_err(|e| e.to_string())?;
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&stats).unwrap_or_else(|_| "{}".into())
                );
            } else {
                print!("{}", bench::format_stats_text(&stats));
            }
            Ok(0)
        }
        Command::Kiyasla { action } => run_kiyasla(action).map(|()| 0),
        Command::Oturum { action } => run_oturum(action).map(|()| 0),
        Command::GeriAl {
            oturum,
            uygula,
            json,
        } => run_geri_al(&oturum, uygula, json).map(|()| 0),
        Command::Olc {
            sure,
            aralik_ms,
            json,
            kaydet,
            etiket,
            komut,
        } => run_olc(sure, aralik_ms, json, kaydet, etiket, komut),
        Command::Run {
            cpular,
            plan,
            json,
            komut,
        } => run_isolated(cpular, plan, json, komut),
        Command::Irq { action } => run_irq(action),
    }
}

fn run_kiyasla(action: KiyaslaAction) -> Result<(), String> {
    match action {
        KiyaslaAction::Baslat {
            ad,
            oyun,
            appid,
            sahne,
            ayarlar,
            cozunurluk,
            surumler,
            log_araligi_ms,
            log_suresi_s,
            isinma,
            esik,
            not,
        } => {
            let mut extra_versions = Vec::new();
            for raw in &surumler {
                extra_versions.push(bench::parse_version_arg(raw).map_err(|e| e.to_string())?);
            }
            let meta = bench::start_round(&NewRound {
                id: ad,
                game: oyun,
                appid,
                scene: sahne,
                settings: ayarlar,
                resolution: cozunurluk,
                extra_versions,
                log_interval_ms: log_araligi_ms,
                log_duration_s: log_suresi_s,
                warmup_cut_s: isinma,
                min_effect_pct: esik,
                notes: not,
            })
            .map_err(|e| e.to_string())?;
            println!("Tur oluşturuldu: {}", meta.round_id);
            println!(
                "Dizin: {}",
                bench::round_dir(&meta.round_id)
                    .map_err(|e| e.to_string())?
                    .display()
            );
            println!(
                "Oyun: {} | Sahne: {} | Ayarlar sha256: {} | Eşik: {:.2}%",
                meta.game, meta.scene, meta.settings_hash, meta.min_effect_pct
            );
            println!("Sürümler: {}", format_versions(&meta.versions));
            println!(
                "\nSonraki adımlar:\n  1) Dönüşümlü en az {} baseline + {} candidate koşusu ekleyin:\n     oyunmodu kiyasla ekle --tur {} --faz baseline --log <csv>\n     oyunmodu kiyasla ekle --tur {} --faz candidate --log <csv>\n  2) Ön rapor: oyunmodu kiyasla rapor --tur {}\n  3) Aynı meta ile ayrı bir doğrulama turu başlatıp baseline'ı yeniden ölçün; nihai rapor:\n     oyunmodu kiyasla rapor --tur {} --dogrulama <dogrulama-turu>",
                bench::MIN_RUNS_PER_PHASE,
                bench::MIN_RUNS_PER_PHASE,
                meta.round_id,
                meta.round_id,
                meta.round_id,
                meta.round_id
            );
        }
        KiyaslaAction::Ekle { tur, faz, log } => {
            let meta = bench::add_run(&tur, faz, &log).map_err(|e| e.to_string())?;
            println!(
                "Koşu eklendi: {} (tur {}, faz {}, sıra {}, örnek {})",
                meta.run_id,
                meta.round_id,
                meta.phase.as_str(),
                meta.order_index,
                meta.samples
            );
            if !meta.warnings.is_empty() {
                println!("Uyarılar:");
                for w in &meta.warnings {
                    println!("  - {w}");
                }
            }
        }
        KiyaslaAction::Rapor {
            tur,
            dogrulama,
            json,
        } => {
            let report =
                bench::build_report(&tur, dogrulama.as_deref()).map_err(|e| e.to_string())?;
            if json {
                println!("{}", report.to_json_pretty());
            } else {
                print!("{}", report.format_text());
            }
        }
        KiyaslaAction::Listele => {
            let rounds = bench::list_rounds().map_err(|e| e.to_string())?;
            if rounds.is_empty() {
                println!("Kayıtlı tur yok ({}).", bench::rounds_root().display());
            } else {
                println!("Kayıtlı turlar ({}):", rounds.len());
                for r in &rounds {
                    let runs = bench::load_run_metas(&r.round_id)
                        .map(|m| m.len())
                        .unwrap_or(0);
                    println!(
                        "  {:<24} {:<10} {:<28} {} koşu  {}{}",
                        r.round_id,
                        r.game,
                        r.scene,
                        runs,
                        r.created_at,
                        if r.appid.is_some() {
                            format!("  appid={}", r.appid.unwrap_or(0))
                        } else {
                            String::new()
                        }
                    );
                }
            }
        }
    }
    Ok(())
}

fn run_oturum(action: OturumAction) -> Result<(), String> {
    match action {
        OturumAction::Listele { json } => {
            let sessions = session::list_sessions().map_err(|e| e.to_string())?;
            let views: Vec<session::SessionView> = sessions.iter().map(session::view).collect();
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&views).unwrap_or_else(|_| "[]".into())
                );
            } else if views.is_empty() {
                println!(
                    "Kayıtlı oturum yok ({}).",
                    session::sessions_root().display()
                );
            } else {
                println!("Kayıtlı oturumlar ({}):", views.len());
                for v in &views {
                    let s = &v.session;
                    println!(
                        "  {:<28} {:<24} değişiklik={} pid={} {}",
                        s.session_id,
                        session::effective_state_tr(s),
                        s.changes.len(),
                        s.pid.map(|p| p.to_string()).unwrap_or_else(|| "-".into()),
                        s.created_at
                    );
                }
            }
        }
        OturumAction::Goster { oturum, json } => {
            let s = session::load_session(&oturum).map_err(|e| e.to_string())?;
            let v = session::view(&s);
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&v).unwrap_or_else(|_| "{}".into())
                );
            } else {
                println!("Oturum: {}", s.session_id);
                println!(
                    "Durum: {} ({}) | oluşturma: {} | güncelleme: {}",
                    session::effective_state_tr(&s),
                    s.status.label_tr(),
                    s.created_at,
                    s.updated_at
                );
                println!(
                    "PID: {} | komut: {}",
                    s.pid.map(|p| p.to_string()).unwrap_or_else(|| "-".into()),
                    s.command
                        .as_ref()
                        .map(|c| c.join(" "))
                        .unwrap_or_else(|| "-".into())
                );
                if let Some(closed) = &s.closed_at {
                    println!("Kapanış: {closed}");
                }
                if s.changes.is_empty() {
                    println!("Değişiklik yok.");
                } else {
                    println!("Değişiklikler:");
                    for c in &s.changes {
                        println!("  - {}", c.summary_tr());
                    }
                }
                if !s.notes.is_empty() {
                    println!("Notlar:");
                    for n in &s.notes {
                        println!("  - {n}");
                    }
                }
                if s.status == SessionStatus::Active {
                    println!(
                        "Geri alma: oyunmodu geri-al --oturum {} --uygula",
                        s.session_id
                    );
                }
            }
        }
    }
    Ok(())
}

fn run_geri_al(oturum: &str, uygula: bool, json: bool) -> Result<(), String> {
    let s = session::load_session(oturum).map_err(|e| e.to_string())?;
    match s.status {
        SessionStatus::Active => {}
        SessionStatus::Restored => {
            return Err(format!("Oturum zaten geri alınmış: {oturum}"));
        }
        SessionStatus::Failed => {
            return Err(format!(
                "Oturum başarısız olarak kapatılmış; geri alınacak değişiklik yok: {oturum}"
            ));
        }
    }
    if !uygula {
        let view = session::view(&s);
        let ops = session::pending_restore_ops(&s);
        if json {
            let value = serde_json::json!({
                "session": view,
                "requires_apply": true,
                "pending_restore_ops": ops,
            });
            println!(
                "{}",
                serde_json::to_string_pretty(&value).unwrap_or_else(|_| "{}".into())
            );
        } else {
            println!(
                "Oturum: {} | durum: {}",
                s.session_id,
                session::effective_state_tr(&s)
            );
            if s.pid.is_some_and(session::is_pid_alive) {
                println!(
                    "Uyarı: oturum sahibi süreç (PID {}) hâlâ çalışıyor; geri alma bu sürecin kullandığı geçici değişiklikleri şimdi geri yazar.",
                    s.pid.unwrap_or(0)
                );
            }
            if s.changes.is_empty() {
                println!("Geri alınacak değişiklik yok.");
            } else {
                println!("Geri yazılacak eski değerler ({}):", s.changes.len());
                for c in &s.changes {
                    println!("  - {}", c.restore_summary_tr());
                }
            }
            println!(
                "Bu yalnızca plandır; root işlemi için `--uygula` ekleyin: oyunmodu geri-al --oturum {} --uygula",
                s.session_id
            );
        }
        return Ok(());
    }
    let res = session::restore_session_with(oturum, priv_runner).map_err(|e| e.to_string())?;
    if json {
        let value = serde_json::json!({
            "session_id": res.session_id,
            "restored_changes": res.restored_changes,
            "operations": res.operations,
            "status": res.status,
            "effective_state": "restored",
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&value).unwrap_or_else(|_| "{}".into())
        );
    } else {
        println!(
            "Oturum {} geri alındı ({} değişiklik, {} işlem).",
            res.session_id, res.restored_changes, res.operations
        );
    }
    Ok(())
}

fn emit_monitor(report: MonitorReport, json: bool, kaydet: bool) -> Result<(), String> {
    let report = if kaydet {
        monitor::save_report(report).map_err(|e| e.to_string())?
    } else {
        report
    };
    if json {
        println!("{}", report.to_json_pretty());
    } else {
        print!("{}", report.format_text());
    }
    Ok(())
}

fn run_olc(
    sure: Option<f64>,
    aralik_ms: u64,
    json: bool,
    kaydet: bool,
    etiket: Option<String>,
    komut: Vec<String>,
) -> Result<u8, String> {
    monitor::validate_interval_ms(aralik_ms)?;
    if !komut.is_empty() && sure.is_some() {
        return Err(
            "Komutla --sure birlikte kullanılamaz; gözlem komut bitince sonlanır.".to_string(),
        );
    }
    let command = if komut.is_empty() {
        None
    } else {
        Some(komut.clone())
    };
    let mut mon = Monitor::new(SystemRoots::default(), aralik_ms, etiket, command.clone());
    let interval = Duration::from_millis(aralik_ms);

    if let Some(cmd) = &command {
        let mut process = ProcessCommand::new(&cmd[0]);
        process.args(&cmd[1..]);
        if json {
            // JSON stdout'u komut çıktısıyla karışmasın: komutun stdout'u stderr'e gider.
            process.stdout(watchdog::stderr_stdio()?);
        }
        let mut child = process
            .spawn()
            .map_err(|e| format!("Gözlenen komut başlatılamadı ({}): {e}", cmd[0]))?;
        let start = Instant::now();
        let mut last_sample_t = 0.0;
        mon.sample(0.0);
        let mut next = interval;
        let status = loop {
            if let Some(st) = child
                .try_wait()
                .map_err(|e| format!("Komut durumu okunamadı: {e}"))?
            {
                break st;
            }
            let elapsed = start.elapsed();
            if elapsed >= next {
                let t = elapsed.as_secs_f64();
                mon.sample(t);
                last_sample_t = t;
                next = elapsed + interval;
                continue;
            }
            let wait = (next - elapsed).min(Duration::from_millis(20));
            std::thread::sleep(wait);
        };
        let elapsed = start.elapsed().as_secs_f64();
        if elapsed > last_sample_t + 0.001 {
            mon.sample(elapsed);
        }
        let code = exit_code_from_status(status);
        let report = mon.finish(Some(code));
        emit_monitor(report, json, kaydet)?;
        return Ok((code & 0xff) as u8);
    }

    let duration = sure.unwrap_or(monitor::DEFAULT_DURATION_S);
    monitor::validate_schedule(duration, aralik_ms)?;
    let start = Instant::now();
    let total = Duration::from_secs_f64(duration);
    let mut last_sample_t = 0.0;
    mon.sample(0.0);
    loop {
        let elapsed = start.elapsed();
        if elapsed >= total {
            break;
        }
        let remaining = total - elapsed;
        std::thread::sleep(interval.min(remaining));
        let t = start.elapsed().as_secs_f64();
        if t > last_sample_t + 1e-9 {
            mon.sample(t);
            last_sample_t = t;
        }
    }
    let elapsed = start.elapsed().as_secs_f64();
    if elapsed > last_sample_t + 1e-9 {
        mon.sample(elapsed);
    }
    let report = mon.finish(None);
    emit_monitor(report, json, kaydet)?;
    Ok(0)
}

fn run_isolated(
    cpular: Option<String>,
    plan_only: bool,
    json: bool,
    komut: Vec<String>,
) -> Result<u8, String> {
    if json && !plan_only {
        return Err(
            "--json yalnızca --plan ile kullanılabilir; komut çalışırken stdout komuta aittir."
                .to_string(),
        );
    }
    let choice = match cpular {
        Some(raw) => CpuChoice::Explicit(topology::parse_cpu_list_strict(&raw)?),
        None => CpuChoice::Auto,
    };
    let roots = SystemRoots::default();
    let env = isolate::host_env();
    let plan = isolate::plan_isolation(&roots, &env, &choice, &komut).map_err(|e| e.to_string())?;
    if plan_only {
        if json {
            println!("{}", plan.to_json_pretty());
        } else {
            print!("{}", plan.format_text());
        }
        return Ok(0);
    }
    if !plan.applicable {
        return Err(format!(
            "İzolasyon bu sistemde uygulanamaz: {}",
            plan.warnings.join("; ")
        ));
    }
    // Plan insan okunur özet olarak stderr'e yazılır; komutun stdout'u temiz kalır.
    eprint!("{}", plan.format_text());
    let _ = std::io::Write::flush(&mut std::io::stderr());
    let code = isolate::run_plan_with(&plan, isolate::run_argv).map_err(|e| e.to_string())?;
    Ok(code.clamp(0, 255) as u8)
}

fn irq_selection(args: &IrqSelectionArgs) -> Result<IrqSelection, String> {
    if args.gpu && !args.hatlar.is_empty() {
        return Err("--gpu ve --hat birlikte kullanılamaz.".to_string());
    }
    if args.hatlar.is_empty() {
        Ok(IrqSelection::Gpu)
    } else {
        Ok(IrqSelection::Irqs(args.hatlar.clone()))
    }
}

fn build_irq_plan(args: &IrqSelectionArgs) -> Result<irqroute::IrqPlan, String> {
    let target = topology::parse_cpu_list_strict(&args.cpular)?;
    let selection = irq_selection(args)?;
    irqroute::plan_irq_move_with(
        &SystemRoots::default(),
        &target,
        &selection,
        args.paylasimli,
    )
    .map_err(|e| e.to_string())
}

fn run_irq(action: IrqAction) -> Result<u8, String> {
    match action {
        IrqAction::Planla { selection, json } => {
            let plan = build_irq_plan(&selection)?;
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&plan).unwrap_or_else(|_| "{}".into())
                );
            } else {
                print!("{}", plan.format_text());
            }
            Ok(0)
        }
        IrqAction::Uygula {
            selection,
            uygula,
            json,
            komut,
        } => {
            let plan = build_irq_plan(&selection)?;
            if !uygula {
                if json {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&plan).unwrap_or_else(|_| "{}".into())
                    );
                    eprintln!("Uygulamak için --uygula ekleyin.");
                } else {
                    print!("{}", plan.format_text());
                }
                return Ok(0);
            }
            if plan.selected == 0 {
                return Err("Seçili IRQ hattı yok; uygulanacak değişiklik bulunmuyor.".to_string());
            }
            // Root işleminden önce planı ve geri alma yöntemini açıkça göster.
            // JSON modunda veya bir komut sarmalanıyorsa plan stderr'e gider;
            // böylece stdout yalnızca JSON/komut çıktısına kalır.
            let plan_to_stderr = json || !komut.is_empty();
            if plan_to_stderr {
                eprint!("{}", plan.format_text());
                let _ = std::io::Write::flush(&mut std::io::stderr());
            } else {
                print!("{}", plan.format_text());
                let _ = std::io::Write::flush(&mut std::io::stdout());
            }
            let command = if komut.is_empty() {
                None
            } else {
                Some(komut.clone())
            };
            // Komut sarmalanıyorsa oturum sahibi bu süreçtir; komut olmadan
            // (elle `geri-al` bekleyen) oturumun sahibi yoktur.
            let owner_pid = command.as_ref().map(|_| std::process::id());
            let outcome = irqroute::apply_plan_with(&plan, owner_pid, command.clone(), priv_runner)
                .map_err(|e| e.to_string())?;
            let session_id = outcome.session.session_id.clone();

            if let Some(cmd) = command {
                eprintln!(
                    "Geçici IRQ değişikliği etkin (oturum {session_id}); komut çalışıyor ve çıkışta otomatik geri alınacak."
                );
                let once = Arc::new(RestoreOnce::new());
                let sid = session_id.clone();
                let restore_closure = move || -> Result<(), String> {
                    session::restore_session_with(&sid, priv_runner)
                        .map(|_| ())
                        .map_err(|e| e.to_string())
                };
                let guarded = watchdog::run_guarded_command(&cmd, once, restore_closure, json)
                    .map_err(|e| format!("Gözetimli komut başlatılamadı: {e}"))?;
                let restore_ok = guarded.restore.is_ok();
                let restore_err = guarded.restore.as_ref().err().cloned();
                if json {
                    let value = serde_json::json!({
                        "session_id": session_id,
                        "applied_lines": outcome.applied_lines,
                        "command_exit_code": guarded.exit_code,
                        "restored": restore_ok,
                        "restore_error": restore_err,
                    });
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&value).unwrap_or_else(|_| "{}".into())
                    );
                } else if restore_ok {
                    eprintln!("Oturum {session_id} geri alındı.");
                }
                if let Some(err) = restore_err {
                    return Err(format!(
                        "Oturum {session_id} geri alınamadı: {err}. Elle geri almak için: oyunmodu geri-al --oturum {session_id} --uygula"
                    ));
                }
                return Ok(guarded.exit_code);
            }

            if json {
                let value = serde_json::json!({
                    "session": outcome.session,
                    "applied_lines": outcome.applied_lines,
                    "requires_restore": true,
                    "restore_command": format!("oyunmodu geri-al --oturum {session_id} --uygula"),
                });
                println!(
                    "{}",
                    serde_json::to_string_pretty(&value).unwrap_or_else(|_| "{}".into())
                );
            } else {
                println!(
                    "Geçici IRQ değişiklikleri uygulandı: {} hat | oturum {}",
                    outcome.applied_lines, session_id
                );
                println!("Geri almak için: oyunmodu geri-al --oturum {session_id} --uygula");
            }
            Ok(0)
        }
    }
}

fn format_versions(versions: &std::collections::BTreeMap<String, String>) -> String {
    versions
        .iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join(", ")
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(cli) {
        Ok(code) => ExitCode::from(code),
        Err(e) => {
            eprintln!("HATA: {e}");
            ExitCode::FAILURE
        }
    }
}
