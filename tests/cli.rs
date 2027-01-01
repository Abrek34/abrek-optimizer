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
fn oyunmodu_help_lists_discovery_command() {
    let out = oyunmodu_bin().arg("--help").output().unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("kesif"), "{stdout}");
    assert!(stdout.contains("0. aşama"), "{stdout}");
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
