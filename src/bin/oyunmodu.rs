//! `oyunmodu` — ölçüm tabanlı oyun performansı yardımcısı CLI'si.
//!
//! Aşama 0 (`kesif`): sistemi değiştirmeden topoloji, GPU/IRQ, cgroup, sched_ext,
//! GameMode ve araç envanterini raporlar.
//!
//! Aşama 1 (`analiz`, `kiyasla`): MangoHud CSV'lerini arşivler, istatistiksel
//! kıyaslama yapar ve nihai iddia için ayrı doğrulama turu ister.

use clap::{Parser, Subcommand};
use std::path::PathBuf;
use std::process::ExitCode;

use abrek_optimizer::oyunmodu::bench::{self, NewRound, Phase};

#[derive(Parser, Debug)]
#[command(
    name = "oyunmodu",
    version,
    about = "Ölçüm tabanlı oyun performansı yardımcısı (Abrek Optimizer)",
    long_about = "Oyun performansını ölçen, yalnızca kanıtlanmış ayarları uygulayan ve her değişikliği geri alabilen komut satırı aracı. 0. aşama keşif ve 1. aşama kıyaslama hazırdır."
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

fn parse_phase(raw: &str) -> Result<Phase, String> {
    Phase::parse(raw).ok_or_else(|| {
        format!("Geçersiz faz '{raw}'; baseline/temel veya candidate/aday kullanın.")
    })
}

fn run(cli: Cli) -> Result<(), bench::BenchError> {
    match cli.command {
        Command::Kesif { json } => {
            let report = abrek_optimizer::oyunmodu::discover::DiscoveryReport::collect();
            if json {
                println!("{}", report.to_json_pretty());
            } else {
                print!("{}", report.format_text());
            }
        }
        Command::Analiz {
            log,
            isinma,
            log_araligi_ms,
            json,
        } => {
            let stats = bench::analyze_file(&log, isinma, log_araligi_ms)?;
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&stats).unwrap_or_else(|_| "{}".into())
                );
            } else {
                print!("{}", bench::format_stats_text(&stats));
            }
        }
        Command::Kiyasla { action } => match action {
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
                    extra_versions.push(bench::parse_version_arg(raw)?);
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
                })?;
                println!("Tur oluşturuldu: {}", meta.round_id);
                println!("Dizin: {}", bench::round_dir(&meta.round_id)?.display());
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
                let meta = bench::add_run(&tur, faz, &log)?;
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
                let report = bench::build_report(&tur, dogrulama.as_deref())?;
                if json {
                    println!("{}", report.to_json_pretty());
                } else {
                    print!("{}", report.format_text());
                }
            }
            KiyaslaAction::Listele => {
                let rounds = bench::list_rounds()?;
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
        },
    }
    Ok(())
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
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("HATA: {e}");
            ExitCode::FAILURE
        }
    }
}
