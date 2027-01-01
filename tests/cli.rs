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
    for needle in [
        "kesif",
        "analiz",
        "kiyasla",
        "oturum",
        "geri-al",
        "olc",
        "run",
        "irq",
        "0. aşama",
        "1. aşama",
        "2. aşama",
        "4. aşama",
        "5. aşama",
        "6. aşama",
    ] {
        assert!(stdout.contains(needle), "{needle} yok:\n{stdout}");
    }
    for sub in ["planla", "uygula"] {
        let out = oyunmodu_bin().args(["irq", "--help"]).output().unwrap();
        assert!(out.status.success());
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(text.contains(sub), "irq --help içinde {sub} yok:\n{text}");
    }
}

/// `/sys/devices/system/cpu/online` içeriğini CPU listesine çevirir (testler
/// yalnızca çevrimiçi CPU'lara referans verir; sabit CPU numarası varsaymaz).
fn online_cpus() -> Vec<u32> {
    let text = std::fs::read_to_string("/sys/devices/system/cpu/online").unwrap_or_default();
    let mut out = Vec::new();
    for part in text.trim().split(',') {
        if part.is_empty() {
            continue;
        }
        if let Some((a, b)) = part.split_once('-') {
            if let (Ok(a), Ok(b)) = (a.parse::<u32>(), b.parse::<u32>()) {
                if b >= a && b - a <= 4096 {
                    out.extend(a..=b);
                }
            }
        } else if let Ok(c) = part.parse::<u32>() {
            out.push(c);
        }
    }
    out.sort_unstable();
    out.dedup();
    out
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

#[test]
fn oyunmodu_oturum_and_geri_al_plan_are_readonly_and_validated() {
    let tmp = cli_temp_dir("oturum");
    let state = tmp.join("state");
    let run = |args: &[&str]| {
        oyunmodu_bin()
            .args(args)
            .env("ABREK_STATE_DIR", &state)
            .output()
            .unwrap()
    };

    // Boş durum: liste boş dizi, metin çıktısı bilgilendirici.
    let empty = run(&["oturum", "listele", "--json"]);
    assert!(
        empty.status.success(),
        "{}",
        String::from_utf8_lossy(&empty.stderr)
    );
    let v: serde_json::Value = serde_json::from_slice(&empty.stdout).expect("geçerli JSON");
    assert_eq!(v.as_array().unwrap().len(), 0);
    let empty_txt = run(&["oturum", "listele"]);
    assert!(empty_txt.status.success());
    assert!(String::from_utf8_lossy(&empty_txt.stdout).contains("Kayıtlı oturum yok"));

    let sessions_dir = state.join("oyunmodu").join("sessions");
    std::fs::create_dir_all(&sessions_dir).unwrap();
    let session_json = |id: &str, created: &str, pid: u32, status: &str| {
        let mut v = serde_json::json!({
            "schema_version": 1,
            "session_id": id,
            "created_at": created,
            "updated_at": created,
            "closed_at": if status == "active" { serde_json::Value::Null } else { serde_json::json!(created) },
            "pid": pid,
            "command": ["oyun", "--test"],
            "status": status,
            "changes": [
                {
                    "kind": "irq_affinity",
                    "irq": 16,
                    "labels": "vmwgfx",
                    "old_cpus": "0-11",
                    "new_cpus": "0-3"
                }
            ],
            "notes": ["elle oluşturulmuş test oturumu"]
        });
        if status == "restored" || status == "failed" {
            v["changes"] = serde_json::json!([]);
        }
        v
    };
    let write_session = |id: &str, value: &serde_json::Value| {
        std::fs::write(
            sessions_dir.join(format!("{id}.json")),
            serde_json::to_string_pretty(value).unwrap(),
        )
        .unwrap();
    };
    write_session(
        "20270101-120000",
        &session_json(
            "20270101-120000",
            "2027-01-01T12:00:00Z",
            u32::MAX,
            "active",
        ),
    );
    let live_pid = std::process::id();
    write_session(
        "20270101-120001",
        &session_json(
            "20270101-120001",
            "2027-01-01T12:00:01Z",
            live_pid,
            "active",
        ),
    );
    write_session(
        "20270101-120002",
        &session_json("20270101-120002", "2027-01-01T12:00:02Z", 0, "restored"),
    );
    write_session(
        "20270101-120003",
        &session_json("20270101-120003", "2027-01-01T12:00:03Z", 0, "failed"),
    );
    // Bozuk dosya listeyi çökertmez; açıkça istenince anlaşılır hata verir.
    std::fs::write(sessions_dir.join("bozuk.json"), "{bozuk").unwrap();

    let list = run(&["oturum", "listele", "--json"]);
    assert!(
        list.status.success(),
        "{}",
        String::from_utf8_lossy(&list.stderr)
    );
    let views: serde_json::Value = serde_json::from_slice(&list.stdout).expect("geçerli JSON");
    let views = views.as_array().unwrap();
    assert_eq!(views.len(), 4, "bozuk dosya listelenmemeli");
    let find = |id: &str| {
        views
            .iter()
            .find(|v| v["session_id"] == id)
            .unwrap_or_else(|| panic!("{id} yok"))
    };
    assert_eq!(find("20270101-120000")["effective_state"], "stale");
    assert_eq!(find("20270101-120000")["pid_alive"], false);
    assert_eq!(find("20270101-120001")["effective_state"], "active");
    assert_eq!(find("20270101-120001")["pid_alive"], true);
    assert_eq!(find("20270101-120002")["effective_state"], "restored");
    assert_eq!(find("20270101-120003")["effective_state"], "failed");

    let list_txt = run(&["oturum", "listele"]);
    assert!(list_txt.status.success());
    let stdout = String::from_utf8_lossy(&list_txt.stdout);
    assert!(
        stdout.contains("sahipsiz/çökük (geri alma bekliyor)"),
        "{stdout}"
    );
    assert!(stdout.contains("20270101-120000"), "{stdout}");

    let show = run(&["oturum", "goster", "--oturum", "20270101-120000"]);
    assert!(show.status.success());
    let stdout = String::from_utf8_lossy(&show.stdout);
    for needle in [
        "Oturum: 20270101-120000",
        "sahipsiz/çökük (geri alma bekliyor)",
        "IRQ 16 (vmwgfx): CPU 0-11 → 0-3",
        "elle oluşturulmuş test oturumu",
        "oyunmodu geri-al --oturum 20270101-120000 --uygula",
    ] {
        assert!(stdout.contains(needle), "{needle} yok:\n{stdout}");
    }
    let show_json = run(&["oturum", "goster", "--oturum", "20270101-120000", "--json"]);
    assert!(show_json.status.success());
    let sj: serde_json::Value = serde_json::from_slice(&show_json.stdout).expect("geçerli JSON");
    assert_eq!(sj["effective_state"], "stale");
    assert_eq!(sj["changes"][0]["kind"], "irq_affinity");
    assert_eq!(sj["changes"][0]["old_cpus"], "0-11");

    // `geri-al` (--uygula yok) yalnızca plandır; root çağırmaz, oturumu değiştirmez.
    let plan = run(&["geri-al", "--oturum", "20270101-120000"]);
    assert!(
        plan.status.success(),
        "{}",
        String::from_utf8_lossy(&plan.stderr)
    );
    let stdout = String::from_utf8_lossy(&plan.stdout);
    for needle in [
        "Geri yazılacak eski değerler (1):",
        "IRQ 16 (vmwgfx): CPU 0-3 → 0-11 (eski değer)",
        "Bu yalnızca plandır",
        "--uygula",
    ] {
        assert!(stdout.contains(needle), "{needle} yok:\n{stdout}");
    }
    let plan_json = run(&["geri-al", "--oturum", "20270101-120000", "--json"]);
    assert!(plan_json.status.success());
    let pj: serde_json::Value = serde_json::from_slice(&plan_json.stdout).expect("geçerli JSON");
    assert_eq!(pj["requires_apply"], true);
    assert_eq!(pj["pending_restore_ops"][0]["op"], "irq_affinity");
    assert_eq!(pj["pending_restore_ops"][0]["irq"], 16);
    assert_eq!(pj["pending_restore_ops"][0]["cpus"], "0-11");
    assert_eq!(pj["session"]["effective_state"], "stale");
    let unchanged: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(sessions_dir.join("20270101-120000.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(unchanged["status"], "active");
    assert_eq!(unchanged["notes"].as_array().unwrap().len(), 1);

    // Sahibi yaşayan oturum için plan uyarı verir.
    let live = run(&["geri-al", "--oturum", "20270101-120001"]);
    assert!(live.status.success());
    let stdout = String::from_utf8_lossy(&live.stdout);
    assert!(stdout.contains("oturum sahibi süreç"), "{stdout}");
    assert!(stdout.contains(&format!("PID {live_pid}")), "{stdout}");

    // Geri alınmış/başarısız oturumlar root çağrılmadan reddedilir (--uygula ile bile).
    for (id, expected) in [
        ("20270101-120002", "zaten geri alınmış"),
        ("20270101-120003", "başarısız olarak kapatılmış"),
    ] {
        let out = run(&["geri-al", "--oturum", id, "--uygula"]);
        assert_eq!(out.status.code(), Some(1), "{id}");
        assert!(
            String::from_utf8_lossy(&out.stderr).contains(expected),
            "{id}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    // Geçersiz kimlik, var olmayan ve bozuk oturum anlaşılır hatayla reddedilir.
    let traversal = run(&["oturum", "goster", "--oturum", "../../etc/passwd"]);
    assert_eq!(traversal.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&traversal.stderr).contains("Geçersiz oturum adı"));
    assert!(traversal.stdout.is_empty());
    let missing = run(&["oturum", "goster", "--oturum", "yok-boyle"]);
    assert_eq!(missing.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&missing.stderr).contains("HATA"));
    let corrupt = run(&["oturum", "goster", "--oturum", "bozuk"]);
    assert_eq!(corrupt.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&corrupt.stderr).contains("bozuk"));
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn oyunmodu_olc_json_archive_and_command_mode() {
    let tmp = cli_temp_dir("olc");
    let state = tmp.join("state");
    let run = |args: &[&str]| {
        oyunmodu_bin()
            .args(args)
            .env("ABREK_STATE_DIR", &state)
            .output()
            .unwrap()
    };

    let out = run(&[
        "olc",
        "--json",
        "--sure",
        "0.25",
        "--aralik-ms",
        "50",
        "--kaydet",
        "--etiket",
        "cli-test",
    ]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).expect("geçerli JSON");
    assert_eq!(v["stage"], 4);
    assert_eq!(v["schema_version"], 1);
    assert_eq!(v["readonly"], true);
    assert_eq!(v["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(v["label"], "cli-test");
    assert_eq!(v["interval_ms"], 50);
    let samples = v["samples"].as_array().unwrap();
    assert!(samples.len() >= 3, "örnek sayısı: {}", samples.len());
    assert_eq!(v["summary"]["samples"], samples.len());
    assert_eq!(samples[0]["elapsed_s"], 0.0);
    assert!(samples[0]["cpu_busy_pct"].is_null());
    assert!(v["summary"]["psi"].is_object());
    assert!(v["summary"]["irq_rates"].is_array());
    assert!(v["duration_s"].as_f64().unwrap() >= 0.15);
    let archive = v["archive_path"].as_str().expect("arşiv yolu");
    let archive_path = std::path::Path::new(archive);
    assert!(archive_path.starts_with(state.join("oyunmodu").join("monitor")));
    assert!(archive_path.is_file(), "{archive} yok");
    let saved: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(archive_path).unwrap()).unwrap();
    assert_eq!(saved["label"], "cli-test");
    assert_eq!(saved["archive_path"], v["archive_path"]);

    // Metin raporu (kaydetmeden) beklenen bölümleri içerir.
    let text = run(&["olc", "--sure", "0.15", "--aralik-ms", "50"]);
    assert!(
        text.status.success(),
        "{}",
        String::from_utf8_lossy(&text.stderr)
    );
    let stdout = String::from_utf8_lossy(&text.stdout);
    for needle in [
        "4. Aşama",
        "salt okunur",
        "Meşgul",
        "PSI",
        "GPU IRQ",
        "kiyasla",
    ] {
        assert!(stdout.contains(needle), "{needle} yok:\n{stdout}");
    }
    assert!(
        !stdout.contains("Arşiv:"),
        "kaydet verilmeden arşiv yazılmamalı"
    );

    // Komut modu: çıkış kodu korunur; stdout JSON olduğunda komut stdout'u stderr'e gider.
    let cmd_json = run(&[
        "olc",
        "--json",
        "--aralik-ms",
        "50",
        "--",
        "sh",
        "-c",
        r#"printf "komut-%s\n" cikti; exit 7"#,
    ]);
    assert_eq!(cmd_json.status.code(), Some(7));
    let cj: serde_json::Value =
        serde_json::from_slice(&cmd_json.stdout).expect("stdout geçerli JSON olmalı");
    assert_eq!(cj["readonly"], true);
    assert_eq!(cj["command_exit_code"], 7);
    assert_eq!(cj["command"][0], "sh");
    assert_eq!(cj["command"][2], r#"printf "komut-%s\n" cikti; exit 7"#);
    let cmd_stderr = String::from_utf8_lossy(&cmd_json.stderr);
    assert!(cmd_stderr.contains("komut-cikti"), "{cmd_stderr}");
    assert!(!String::from_utf8_lossy(&cmd_json.stdout).contains("komut-cikti"));

    let cmd_text = run(&[
        "olc",
        "--aralik-ms",
        "50",
        "--",
        "sh",
        "-c",
        r#"printf "komut-%s\n" cikti"#,
    ]);
    assert!(
        cmd_text.status.success(),
        "{}",
        String::from_utf8_lossy(&cmd_text.stderr)
    );
    let stdout = String::from_utf8_lossy(&cmd_text.stdout);
    assert!(stdout.contains("komut-cikti"), "{stdout}");
    assert!(stdout.contains("Gözlem Raporu"), "{stdout}");
    assert!(stdout.contains("Komut: sh -c"), "{stdout}");
    assert!(stdout.contains("çıkış kodu: 0"), "{stdout}");

    // Geçersiz kullanım ve başlatılamayan komut hata verir.
    let conflict = run(&["olc", "--sure", "0.5", "--", "true"]);
    assert_eq!(conflict.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&conflict.stderr).contains("birlikte kullanılamaz"));
    let bad_interval = run(&["olc", "--sure", "0.2", "--aralik-ms", "10"]);
    assert_eq!(bad_interval.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&bad_interval.stderr).contains("Örnekleme aralığı"));
    let bad_duration = run(&["olc", "--sure", "0", "--json"]);
    assert_eq!(bad_duration.status.code(), Some(1));
    assert!(bad_duration.stdout.is_empty());
    let bad_cmd = run(&["olc", "--json", "--", "/nonexistent/abrek-komut"]);
    assert_eq!(bad_cmd.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&bad_cmd.stderr).contains("başlatılamadı"));
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn oyunmodu_run_plan_json_and_validation() {
    let cpus = online_cpus();
    if cpus.len() < 2 {
        eprintln!("çevrimiçi CPU sayısı < 2; izolasyon planı testi atlandı");
        return;
    }
    let target = cpus[0];
    let target_s = target.to_string();
    let run = |args: &[&str]| oyunmodu_bin().args(args).output().unwrap();

    let out = run(&[
        "run",
        "--plan",
        "--json",
        "--cpular",
        &target_s,
        "--",
        "/bin/echo",
        "iki kelime",
    ]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).expect("geçerli JSON");
    assert_eq!(v["stage"], 5);
    assert_eq!(v["game_cpus"], serde_json::json!([target]));
    assert_eq!(v["game_list"], target_s);
    let house: Vec<u32> = v["housekeeping_cpus"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_u64().unwrap() as u32)
        .collect();
    assert!(!house.contains(&target));
    assert_eq!(house.len(), cpus.len() - 1);
    assert!(!v["housekeeping_list"].as_str().unwrap().is_empty());
    let unit = v["unit_name"].as_str().unwrap();
    assert!(unit.starts_with("abrek-oyunmodu-"), "{unit}");
    let argv: Vec<String> = v["argv"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_str().unwrap().to_string())
        .collect();
    assert!(argv[0].ends_with("systemd-run"), "{argv:?}");
    for expected in [
        "--user".to_string(),
        "--scope".to_string(),
        "--quiet".to_string(),
        "--collect".to_string(),
        format!("--unit={unit}"),
        "--description=Abrek oyun modu değil".to_string(),
    ]
    .into_iter()
    .take(5)
    {
        assert!(
            argv.contains(&expected),
            "{expected:?} argv'de yok: {argv:?}"
        );
    }
    assert!(argv.contains(&format!(
        "--description=Abrek oyunmodu izolasyonu ({target_s})"
    )));
    let p = argv.iter().position(|a| a == "-p").expect("-p yok");
    assert_eq!(argv[p + 1], format!("AllowedCPUs={target_s}"));
    let dash = argv.iter().position(|a| a == "--").expect("-- yok");
    assert_eq!(&argv[dash + 1..], ["/bin/echo", "iki kelime"]);
    assert!(v["applicable"].is_boolean());
    assert!(v["cgroup_v2"].is_boolean());
    assert!(v["cpuset_controller"].is_boolean());
    assert!(v["warnings"].is_array());
    assert!(v["notes"].is_array());

    // Otomatik mod: oyun CPU'ları tüm CPU'ları kaplamaz ve en az bir tanedir.
    let auto = run(&["run", "--plan", "--json", "--", "/bin/true"]);
    assert!(
        auto.status.success(),
        "{}",
        String::from_utf8_lossy(&auto.stderr)
    );
    let av: serde_json::Value = serde_json::from_slice(&auto.stdout).expect("geçerli JSON");
    let game = av["game_cpus"].as_array().unwrap();
    assert!(!game.is_empty());
    assert!(game.len() < cpus.len());
    assert!(av["argv"]
        .as_array()
        .unwrap()
        .iter()
        .any(|a| a.as_str().unwrap().starts_with("AllowedCPUs=")));

    let text = run(&["run", "--plan", "--cpular", &target_s, "--", "/bin/true"]);
    assert!(
        text.status.success(),
        "{}",
        String::from_utf8_lossy(&text.stderr)
    );
    let stdout = String::from_utf8_lossy(&text.stdout);
    for needle in [
        "5. Aşama",
        "CPU İzolasyon Planı",
        "Root işlemi yok",
        "otomatik kaldırılır",
        "AllowedCPUs=",
    ] {
        assert!(stdout.contains(needle), "{needle} yok:\n{stdout}");
    }

    // Geçersiz CPU listeleri ve komut eksikliği reddedilir.
    let offline_cpu = (0..=65535u32)
        .find(|c| !cpus.contains(c))
        .expect("boş CPU kimliği yok");
    let offline_s = offline_cpu.to_string();
    let offline = run(&["run", "--plan", "--cpular", &offline_s, "--", "/bin/true"]);
    assert_eq!(offline.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&offline.stderr).contains("Çevrimdışı"),
        "{}",
        String::from_utf8_lossy(&offline.stderr)
    );
    for bad in [
        "0-3, 8", " 0", "0-3,", "3-1", "abc", "", "65536", "999999", "0-4097",
    ] {
        let out = run(&["run", "--plan", "--cpular", bad, "--", "/bin/true"]);
        assert_eq!(out.status.code(), Some(1), "{bad:?}");
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("HATA"),
            "{bad:?}"
        );
    }
    let json_only = run(&["run", "--json", "--", "/bin/true"]);
    assert_eq!(json_only.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&json_only.stderr).contains("--json yalnızca --plan"));
    let no_cmd = run(&["run", "--plan", "--json"]);
    assert_eq!(no_cmd.status.code(), Some(2));
}

#[test]
fn oyunmodu_irq_plan_json_and_validation() {
    let cpus = online_cpus();
    if cpus.is_empty() {
        eprintln!("çevrimiçi CPU bulunamadı; IRQ planı testi atlandı");
        return;
    }
    let target = cpus[0];
    let target_s = target.to_string();
    let run = |args: &[&str]| oyunmodu_bin().args(args).output().unwrap();

    let out = run(&["irq", "planla", "--cpular", &target_s, "--json"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).expect("geçerli JSON");
    assert_eq!(v["target_cpus"], serde_json::json!([target]));
    assert_eq!(v["target_list"], target_s);
    let lines = v["lines"].as_array().expect("lines dizisi");
    let selected = lines.iter().filter(|l| l["selected"] == true).count();
    assert_eq!(v["selected"].as_u64().unwrap() as usize, selected);
    for l in lines {
        assert!(l["irq"].as_u64().unwrap() >= 1);
        assert!(l["labels"].is_string());
        assert!(l["old_cpus"].is_string());
        assert_eq!(l["new_cpus"], target_s);
        assert!(l["selected"].is_boolean());
        assert!(l["shared"].is_boolean());
    }
    assert!(v["warnings"].is_array());

    let gpu = run(&["irq", "planla", "--cpular", &target_s, "--gpu", "--json"]);
    assert!(
        gpu.status.success(),
        "{}",
        String::from_utf8_lossy(&gpu.stderr)
    );
    let gv: serde_json::Value = serde_json::from_slice(&gpu.stdout).expect("geçerli JSON");
    assert_eq!(gv["target_list"], target_s);
    assert!(gv["lines"].is_array());

    let text = run(&["irq", "planla", "--cpular", &target_s]);
    assert!(
        text.status.success(),
        "{}",
        String::from_utf8_lossy(&text.stderr)
    );
    let stdout = String::from_utf8_lossy(&text.stdout);
    for needle in [
        "IRQ CPU Yönlendirme Planı",
        "Hedef CPU'lar:",
        "--uygula",
        "geri-al --oturum",
    ] {
        assert!(stdout.contains(needle), "{needle} yok:\n{stdout}");
    }

    // `irq uygula` --uygula olmadan yalnızca planı gösterir (root çağrısı yok).
    let dry = run(&["irq", "uygula", "--cpular", &target_s, "--json"]);
    assert!(
        dry.status.success(),
        "{}",
        String::from_utf8_lossy(&dry.stderr)
    );
    let dv: serde_json::Value = serde_json::from_slice(&dry.stdout).expect("geçerli JSON");
    assert_eq!(dv["target_list"], target_s);
    assert!(String::from_utf8_lossy(&dry.stderr).contains("--uygula"));

    // Geçersiz IRQ/CPU ve çelişkili seçim reddedilir.
    for args in [
        vec![
            "irq", "planla", "--cpular", &target_s, "--hat", "0", "--json",
        ],
        vec![
            "irq", "planla", "--cpular", &target_s, "--hat", "65536", "--json",
        ],
        vec!["irq", "planla", "--cpular", "999999", "--json"],
        vec!["irq", "planla", "--cpular", "bozuk", "--json"],
        vec![
            "irq", "planla", "--cpular", &target_s, "--gpu", "--hat", "16", "--json",
        ],
    ] {
        let out = run(&args);
        assert_eq!(out.status.code(), Some(1), "{args:?}");
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("HATA"),
            "{args:?}"
        );
        assert!(out.stdout.is_empty(), "{args:?}");
    }
    // Sayısal olmayan --hat değeri clap tarafından kullanım hatasıyla (2) reddedilir.
    let bad_hat = run(&[
        "irq", "planla", "--cpular", &target_s, "--hat", "abc", "--json",
    ]);
    assert_eq!(bad_hat.status.code(), Some(2));
    assert!(bad_hat.stdout.is_empty());
    assert!(!bad_hat.stderr.is_empty());
}
