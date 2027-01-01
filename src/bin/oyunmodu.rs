//! `oyunmodu` — ölçüm tabanlı oyun performansı yardımcısı CLI'si.
//!
//! Bu sürümde 0. aşama (`kesif`) komutu bulunur: sistemi değiştirmeden
//! topoloji, GPU/IRQ, cgroup, sched_ext, GameMode ve araç envanterini raporlar.

use clap::{Parser, Subcommand};
use std::process::ExitCode;

#[derive(Parser, Debug)]
#[command(
    name = "oyunmodu",
    version,
    about = "Ölçüm tabanlı oyun performansı yardımcısı (Abrek Optimizer)",
    long_about = "Oyun performansını ölçen, yalnızca kanıtlanmış ayarları uygulayan ve her değişikliği geri alabilen komut satırı aracı. Bu sürümde 0. aşama (keşif) hazırdır."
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
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match cli.command {
        Command::Kesif { json } => {
            let report = abrek_optimizer::oyunmodu::discover::DiscoveryReport::collect();
            if json {
                println!("{}", report.to_json_pretty());
            } else {
                print!("{}", report.format_text());
            }
            ExitCode::SUCCESS
        }
    }
}
