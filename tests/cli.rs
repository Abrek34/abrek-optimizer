//! Uçtan uca CLI testleri (derlenmiş ikili ile).

use std::process::Command;

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_abrek-optimizer"))
}

#[test]
fn version_prints_package_version() {
    for flag in ["--version", "-V"] {
        let out = bin().arg(flag).output().unwrap();
        assert!(out.status.success());
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert_eq!(
            stdout.trim(),
            format!("Abrek Optimizer v{}", env!("CARGO_PKG_VERSION"))
        );
    }
}

#[test]
fn help_lists_cli_commands() {
    let out = bin().arg("--help").output().unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    for needle in [
        "--doctor",
        "--json",
        "--version",
        "--check-update",
        "--recover",
        "--game",
    ] {
        assert!(
            stdout.contains(needle),
            "yardım çıktısında {needle} yok:\n{stdout}"
        );
    }
}

#[test]
fn doctor_json_is_machine_readable_and_exit_code_matches_health() {
    let out = bin().args(["--doctor", "--json"]).output().unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    let v: serde_json::Value = serde_json::from_str(&stdout).expect("geçerli JSON beklenir");
    assert_eq!(v["version"], env!("CARGO_PKG_VERSION"));
    assert!(v["created_at"].as_f64().unwrap_or(0.0) > 0.0);
    assert!(v["kernel"].is_string());
    let checks = v["checks"].as_array().expect("checks dizisi");
    assert!(!checks.is_empty());
    let summary = &v["summary"];
    let ok = summary["ok"].as_u64().unwrap();
    let info = summary["info"].as_u64().unwrap();
    let warn = summary["warn"].as_u64().unwrap();
    let error = summary["error"].as_u64().unwrap();
    assert_eq!(ok + info + warn + error, checks.len() as u64);
    for c in checks {
        assert!(c["id"].is_string());
        assert!(c["title"].is_string());
        assert!(c["detail"].is_string());
        assert!(c["hint"].is_string());
        let status = c["status"].as_str().unwrap();
        assert!(
            matches!(status, "ok" | "info" | "warn" | "error"),
            "{status}"
        );
    }
    assert_eq!(v["healthy"], error == 0);
    let expected_code = if error == 0 { 0 } else { 1 };
    assert_eq!(out.status.code(), Some(expected_code));

    // İnsan okunur çıktı da aynı denetimleri içermeli.
    let text = bin().arg("--doctor").output().unwrap();
    let text_out = String::from_utf8_lossy(&text.stdout);
    assert!(text_out.contains("Abrek Optimizer"), "{text_out}");
    assert_eq!(text.status.code(), Some(expected_code));
}

fn oyunmodu_bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_oyunmodu"))
}

#[test]
fn oyunmodu_help_lists_discovery_and_benchmark_commands() {
    let out = oyunmodu_bin().arg("--help").output().unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    for needle in ["kesif", "analiz", "kiyasla", "0. aşama", "1. aşama"] {
        assert!(stdout.contains(needle), "{needle} yok:\n{stdout}");
    }
}

fn cli_temp_dir(label: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "abrek-cli-{label}-{}-{}",
        std::process::id(),
        chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn oyunmodu_analiz_reads_csv_as_json_and_text() {
    let tmp = cli_temp_dir("analiz");
    let csv = tmp.join("log.csv");
    std::fs::write(
        &csv,
        "fps,frametime,cpu_load,gpu_load,elapsed\n125,8.0,10,40,0.0\n100,10.0,20,50,0.010\n50,20.0,30,60,0.020\n100,10.0,40,70,0.030\n",
    )
    .unwrap();
    let out = oyunmodu_bin()
        .args(["analiz", csv.to_str().unwrap(), "--json"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{:?}", out.status);
    let v: serde_json::Value =
        serde_json::from_str(&String::from_utf8_lossy(&out.stdout)).expect("geçerli JSON");
    assert_eq!(v["samples"], 4);
    assert_eq!(v["weighting"], "frame");
    assert_eq!(v["header"][0], "fps");
    assert!((v["avg_fps"].as_f64().unwrap() - 1000.0 / 12.0).abs() < 1e-6);
    assert!((v["low_1_fps"].as_f64().unwrap() - 50.0).abs() < 1e-6);

    let text = oyunmodu_bin()
        .args(["analiz", csv.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(text.status.success());
    let stdout = String::from_utf8_lossy(&text.stdout);
    assert!(stdout.contains("Ortalama FPS"), "{stdout}");
    assert!(stdout.contains("1% low"), "{stdout}");
    assert!(stdout.contains("0.1% low"), "{stdout}");

    let bad = oyunmodu_bin()
        .args(["analiz", tmp.join("yok.csv").to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(bad.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&bad.stderr).contains("HATA"));
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn oyunmodu_kiyasla_archive_and_report_require_verification() {
    let tmp = cli_temp_dir("kiyasla");
    let state = tmp.join("state");
    let run = |args: &[&str]| {
        oyunmodu_bin()
            .args(args)
            .env("ABREK_STATE_DIR", &state)
            .output()
            .unwrap()
    };
    let out = run(&[
        "kiyasla",
        "baslat",
        "--ad",
        "cs2-cli",
        "--oyun",
        "cs2",
        "--appid",
        "730",
        "--sahne",
        "bot testi",
        "--ayarlar",
        "test ayar seti",
        "--cozunurluk",
        "1920x1080",
        "--surum",
        "surucu=test-1",
        "--log-araligi-ms",
        "0",
        "--isinma",
        "0",
        "--esik",
        "1.0",
    ]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("Tur oluşturuldu: cs2-cli"), "{stdout}");

    // 7 baseline + 7 candidate, dönüşümlü; aday frametime ~%7.5 daha düşük.
    for i in 0..14 {
        let phase = if i % 2 == 0 { "baseline" } else { "candidate" };
        let base = if phase == "baseline" { 8.0 } else { 7.4 };
        let jitter = match i % 3 {
            0 => 0.01,
            1 => -0.01,
            _ => 0.0,
        };
        let ft = base + jitter;
        let path = tmp.join(format!("run-{i}.csv"));
        let mut text = String::from("fps,frametime,elapsed\n");
        for k in 0..20 {
            text.push_str(&format!(
                "{:.4},{:.4},{:.4}\n",
                1000.0 / ft,
                ft,
                k as f64 * ft / 1000.0
            ));
        }
        std::fs::write(&path, text).unwrap();
        let out = run(&[
            "kiyasla",
            "ekle",
            "--tur",
            "cs2-cli",
            "--faz",
            phase,
            "--log",
            path.to_str().unwrap(),
        ]);
        assert!(
            out.status.success(),
            "koşu {i}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    let report = run(&["kiyasla", "rapor", "--tur", "cs2-cli", "--json"]);
    assert!(
        report.status.success(),
        "{}",
        String::from_utf8_lossy(&report.stderr)
    );
    let v: serde_json::Value =
        serde_json::from_str(&String::from_utf8_lossy(&report.stdout)).expect("geçerli JSON");
    assert_eq!(v["final_decision"], "verification_required");
    assert_eq!(v["primary"]["runs_valid"], 14);
    assert_eq!(v["primary"]["baseline_runs"], 7);
    assert_eq!(v["primary"]["candidate_runs"], 7);
    assert_eq!(v["primary"]["order_ok"], true);
    assert_eq!(v["primary"]["outcome"], "gain");
    assert_eq!(v["primary"]["metrics"][0]["metric"], "avg_fps");
    assert_eq!(v["primary"]["metrics"][0]["decision"], "gain");
    assert_eq!(v["primary"]["metrics"][1]["metric"], "low_1_fps");
    assert_eq!(v["primary"]["metrics"][1]["decision"], "gain");
    assert_eq!(v["primary"]["metrics"][2]["metric"], "low_01_fps");

    let text = run(&["kiyasla", "rapor", "--tur", "cs2-cli"]);
    assert!(text.status.success());
    let stdout = String::from_utf8_lossy(&text.stdout);
    assert!(stdout.contains("Kıyaslama Raporu"), "{stdout}");
    assert!(stdout.contains("doğrulama gerekli"), "{stdout}");
    assert!(stdout.contains("0.1% low"), "{stdout}");

    let list = run(&["kiyasla", "listele"]);
    assert!(list.status.success());
    assert!(String::from_utf8_lossy(&list.stdout).contains("cs2-cli"));

    let missing = run(&["kiyasla", "rapor", "--tur", "yok"]);
    assert_eq!(missing.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&missing.stderr).contains("HATA"));
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn oyunmodu_kesif_json_is_valid_and_readonly() {
    let out = oyunmodu_bin().args(["kesif", "--json"]).output().unwrap();
    assert!(out.status.success(), "{:?}", out.status);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let v: serde_json::Value = serde_json::from_str(&stdout).expect("geçerli JSON beklenir");
    assert_eq!(v["stage"], 0);
    assert_eq!(v["readonly"], true);
    assert_eq!(v["version"], env!("CARGO_PKG_VERSION"));
    assert!(v["system"]["kernel"].is_string());
    assert!(v["topology"]["logical_cpus"].as_u64().unwrap() >= 1);
    assert!(v["topology"]["online_cpus"].is_array());
    assert!(v["cgroup"].is_object());
    assert!(v["sched_ext"].is_object());
    assert!(v["irqs"]["notable"].is_array());
    assert!(v["notes"].is_array());
    assert!(v["bottleneck_guide"].as_array().unwrap().len() >= 5);
}

#[test]
fn oyunmodu_kesif_text_report() {
    let out = oyunmodu_bin().arg("kesif").output().unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    for needle in [
        "Keşif Raporu",
        "Topoloji",
        "CPU mu GPU mu? Ölçüm planı:",
        "salt okunur",
    ] {
        assert!(stdout.contains(needle), "{needle} yok:\n{stdout}");
    }
}

#[test]
fn game_wrapper_validates_arguments() {
    let out = bin().arg("--game").output().unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("Kullanım"));

    let out = bin().args(["--game", "abc", "true"]).output().unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("AppID"));

    let out = bin().args(["--game", "-5", "true"]).output().unwrap();
    assert_eq!(out.status.code(), Some(2));

    let out = bin().args(["--game", "730"]).output().unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("komut"));
}
