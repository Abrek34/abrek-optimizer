use std::env;
use std::process::ExitCode;

use abrek_optimizer::{core, i18n, oyunmodu, ui};

pub mod abrek_optimizer_meta {
    pub const VERSION: &str = env!("CARGO_PKG_VERSION");
    pub const APP_NAME: &str = "Abrek Optimizer";
    pub const APP_ID: &str = "abrekoptimizer";
}

use abrek_optimizer_meta::{APP_NAME, VERSION};

fn print_help() {
    println!(
        "{name} v{ver}\n\n\
Kullanım:\n\
  abrek-optimizer                         Grafik arayüzü başlat\n\
  abrek-optimizer --doctor [--json]       Sistem sağlık denetimi\n\
  abrek-optimizer --version               Sürüm bilgisi\n\
  abrek-optimizer --check-update          GitHub Releases güncelleme denetimi\n\
  abrek-optimizer --recover               Yarım kalan oyun oturumu ayarlarını geri yükle\n\
  abrek-optimizer --game <appid> <komut>  Steam oyun sarmalayıcısı\n",
        name = APP_NAME,
        ver = VERSION
    );
}

fn run_cli_doctor(json_mode: bool) -> i32 {
    let report = core::doctor::run_doctor();
    if json_mode {
        println!("{}", report.to_json());
    } else {
        print!("{}", report.format_text());
    }
    core::doctor::doctor_exit_code(&report)
}

fn run_cli_check_update() -> i32 {
    match core::update::check_for_update(VERSION, 6.0, true) {
        Ok((Some(newer), _latest)) => {
            println!("Yeni sürüm mevcut: {} (mevcut: v{})", newer.tag, VERSION);
            if !newer.name.is_empty() {
                println!("Başlık: {}", newer.name);
            }
            println!("İndirme sayfası: {}", newer.url);
            0
        }
        Ok((None, latest)) => {
            println!(
                "Güncel sürümü kullanıyorsunuz: v{} (en son: {})",
                VERSION, latest.tag
            );
            0
        }
        Err(e) => {
            println!("Güncelleme denetlenemedi: {}", e);
            1
        }
    }
}

fn run_cli_recover() -> i32 {
    core::applog::configure();
    let result = core::gamewrap::recover_pending_session();
    match result.status.as_str() {
        "none" => {
            println!("Bekleyen yarım kalmış oyun oturumu yok.");
            0
        }
        "restored" => {
            println!(
                "Yarım kalan oyun oturumu geri yüklendi (snapshot: {}).",
                result.snapshot
            );
            0
        }
        "cleared" => {
            println!("Yarım kalan oturum kaydı temizlendi (geri yükleme gerekmedi).");
            0
        }
        _ => {
            eprintln!(
                "Yarım kalan oturum geri yüklenemedi; bekleyen kayıt korundu (snapshot: {}).",
                result.snapshot
            );
            1
        }
    }
}

fn run_game_wrapper(args: &[String]) -> i32 {
    let idx = match args.iter().position(|a| a == "--game") {
        Some(i) => i,
        None => return 2,
    };
    let rest: Vec<String> = args.iter().skip(idx + 1).cloned().collect();
    if rest.is_empty() {
        eprintln!("Kullanım: abrek-optimizer --game <steam_appid> <oyun komutu...>");
        return 2;
    }
    let appid: i64 = match rest[0].parse() {
        Ok(v) => v,
        Err(_) => {
            eprintln!("Geçersiz Steam AppID: {:?}", rest[0]);
            return 2;
        }
    };
    if appid <= 0 {
        eprintln!("Geçersiz Steam AppID: {}", appid);
        return 2;
    }
    let game_argv: Vec<String> = rest.into_iter().skip(1).collect();
    if game_argv.is_empty() {
        eprintln!("Oyun komutu eksik. Örnek: abrek-optimizer --game 730 %command%");
        return 2;
    }
    core::applog::configure();
    core::gamewrap::run_game_wrapper(appid, &game_argv)
}

fn run_gui() -> i32 {
    core::applog::configure();
    i18n::load();
    match ui::main_window::run() {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("GUI başlatılamadı: {}", e);
            1
        }
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let code = if args.iter().any(|a| a == "--game") {
        run_game_wrapper(&args)
    } else if args.iter().any(|a| a == "--version" || a == "-V") {
        println!("{} v{}", APP_NAME, VERSION);
        0
    } else if args.iter().any(|a| a == "--doctor") {
        run_cli_doctor(args.iter().any(|a| a == "--json"))
    } else if args.iter().any(|a| a == "--check-update") {
        run_cli_check_update()
    } else if args.iter().any(|a| a == "--recover") {
        run_cli_recover()
    } else if let Some(pos) = args.iter().position(|a| a == "--session-watchdog") {
        let parent_pid = args
            .get(pos + 1)
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(0);
        oyunmodu::supervisor::run_parent_watchdog_process(parent_pid)
    } else if args.iter().any(|a| a == "--help" || a == "-h") {
        print_help();
        0
    } else {
        run_gui()
    };
    ExitCode::from(code as u8)
}
