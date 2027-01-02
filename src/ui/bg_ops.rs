//! Ana penceredeki arka plan işlerinin UI'dan bağımsız yürütücüleri.
//!
//! Root gerektiren işlemler `privops` üzerinden yürür; testler yürütücüleri
//! sahte fonksiyonlarla değiştirebilir. Gerçek sistem ayarlarına dokunmadan
//! doğrulama yapılabilmesi için komut dizileri, temizlik ve servis işleri
//! enjekte edilebilir yürütücülerle çalışır.

use serde_json::Value;

use crate::core::cleaner::CleanTarget;
use crate::core::privops::{self, PrivCommand};
use crate::core::snapshot::{self, Snapshot};
use crate::i18n;

/// `privops::run_ops_sync` sonucunu kısa `Result` biçimine çevirir.
pub fn run_priv_ops(ops: &[Value], timeout_secs: u64, stop_on_error: bool) -> Result<(), String> {
    let res = privops::run_ops_sync(ops, timeout_secs, stop_on_error);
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

/// Kullanıcı komutunu (root gerektirmeyen) çalıştırır ve çıktı hatasını döner.
pub fn run_user_argv(argv: &[String]) -> Result<(), String> {
    if argv.is_empty() {
        return Err(i18n::tr("komut yok"));
    }
    let out = std::process::Command::new(&argv[0])
        .args(&argv[1..])
        .env("LC_ALL", "C")
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        let mut msg = String::from_utf8_lossy(&out.stderr).trim().to_string();
        if msg.is_empty() {
            msg = i18n::tr_with(
                "çıkış kodu {code}",
                &[("code", &out.status.code().unwrap_or(-1).to_string())],
            );
        }
        Err(msg)
    }
}

/// Kullanıcı komutunu çalıştırır ve standart çıktı + hata çıktısını döner.
/// Çıktı boşsa `(çıktı yok)` metnini döner.
pub fn run_user_output(argv: &[String]) -> Result<String, String> {
    if argv.is_empty() {
        return Err(i18n::tr("komut yok"));
    }
    let out = std::process::Command::new(&argv[0])
        .args(&argv[1..])
        .env("LC_ALL", "C")
        .output()
        .map_err(|e| e.to_string())?;
    let mut s = String::from_utf8_lossy(&out.stdout).to_string();
    s.push_str(&String::from_utf8_lossy(&out.stderr));
    if s.trim().is_empty() {
        Ok(i18n::tr("(çıktı yok)"))
    } else {
        Ok(s)
    }
}

/// Adımlı bir işlemin (geri yükleme, profil, tweak) sonucu.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StepResult {
    pub ok: bool,
    pub done: usize,
    pub err: String,
}

/// `(etiket, komut)` adımlarını sırayla yürütür; ilk hatada durur.
/// `ops` boş olan komutlar kullanıcı komutu olarak `argv_runner` ile çalışır.
pub fn run_steps_with<O, A>(
    steps: &[(String, PrivCommand)],
    ops_runner: &mut O,
    argv_runner: &mut A,
    ops_timeout_secs: u64,
) -> StepResult
where
    O: FnMut(&[Value], u64) -> Result<(), String>,
    A: FnMut(&[String]) -> Result<(), String>,
{
    let mut out = StepResult {
        ok: true,
        done: 0,
        err: String::new(),
    };
    for (label, cmd) in steps {
        let res = if cmd.ops.is_empty() {
            argv_runner(&cmd.argv)
        } else {
            ops_runner(&cmd.ops, ops_timeout_secs)
        };
        match res {
            Ok(()) => out.done += 1,
            Err(e) => {
                out.ok = false;
                out.err = if label.is_empty() {
                    e
                } else {
                    format!("{label}: {e}")
                };
                break;
            }
        }
    }
    out
}

/// Snapshot geri yükleme adımlarını gerçek `privops` ve kullanıcı komutu
/// yürütücüleriyle çalıştırır.
pub fn run_restore_steps(steps: &[(String, PrivCommand)], ops_timeout_secs: u64) -> StepResult {
    let mut ops = |ops: &[Value], timeout: u64| run_priv_ops(ops, timeout, true);
    let mut argv = run_user_argv;
    run_steps_with(steps, &mut ops, &mut argv, ops_timeout_secs)
}

/// Snapshot'lı plan işlerinin sonucu (profil, oyun tweak'leri, öneriler).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlanOutcome {
    Ok {
        done: usize,
        snapshot: Option<String>,
    },
    Failed {
        done: usize,
        error: String,
        rollback: Option<StepResult>,
    },
    /// `require_snapshot` açıkken snapshot alınamadı; hiçbir komut çalışmadı.
    SnapshotFailed { error: String },
}

/// Önce otomatik snapshot alır, sonra adımları sırayla çalıştırır. Başarıda
/// `son işlem` kaydını günceller; başarısızlıkta snapshot varsa geri yükler.
/// `capture` enjekte edilebilir (testlerde gerçek disk/sistem durumu okunmaz).
pub fn run_plan_with<O, A, C>(
    snapshot_desc: &str,
    steps: &[(String, PrivCommand)],
    require_snapshot: bool,
    ops_timeout_secs: u64,
    ops_runner: &mut O,
    argv_runner: &mut A,
    capture: C,
) -> PlanOutcome
where
    O: FnMut(&[Value], u64) -> Result<(), String>,
    A: FnMut(&[String]) -> Result<(), String>,
    C: FnOnce(&str) -> Result<Snapshot, String>,
{
    let snap = match capture(snapshot_desc) {
        Ok(s) => Some(s),
        Err(e) if require_snapshot => {
            return PlanOutcome::SnapshotFailed {
                error: i18n::tr_with("Snapshot alınamadı: {e}", &[("e", &e)]),
            };
        }
        Err(_) => None,
    };
    let res = run_steps_with(steps, ops_runner, argv_runner, ops_timeout_secs);
    if res.ok {
        if let Some(s) = &snap {
            snapshot::set_last_operation(&s.name, snapshot_desc);
        }
        return PlanOutcome::Ok {
            done: res.done,
            snapshot: snap.map(|s| s.name),
        };
    }
    let rollback = snap.as_ref().map(|s| {
        let restore = snapshot::restore_steps(s, None);
        run_steps_with(&restore, ops_runner, argv_runner, 600)
    });
    PlanOutcome::Failed {
        done: res.done,
        error: res.err,
        rollback,
    }
}

/// Profil uygulama işi (snapshot zorunlu değil; alınamazsa geri alma yok).
pub fn run_profile_job(desc: String, steps: Vec<(String, PrivCommand)>) -> PlanOutcome {
    let mut ops = |ops: &[Value], timeout: u64| run_priv_ops(ops, timeout, true);
    let mut argv = run_user_argv;
    run_plan_with(
        &desc,
        &steps,
        false,
        600,
        &mut ops,
        &mut argv,
        snapshot::capture_auto,
    )
}

/// Oyun tweak'leri işi (snapshot zorunlu; alınamazsa hiçbir komut çalışmaz).
pub fn run_game_tweaks_job(game: String, cmds: Vec<PrivCommand>) -> PlanOutcome {
    let desc = i18n::tr_with("Oyun tweak'leri: {game}", &[("game", &game)]);
    let steps: Vec<(String, PrivCommand)> =
        cmds.into_iter().map(|cmd| (String::new(), cmd)).collect();
    let mut ops = |ops: &[Value], timeout: u64| run_priv_ops(ops, timeout, true);
    let mut argv = run_user_argv;
    run_plan_with(
        &desc,
        &steps,
        true,
        600,
        &mut ops,
        &mut argv,
        snapshot::capture_auto,
    )
}

/// Sistem ayarı komutlarını snapshot zorunlu olarak uygular; snapshot
/// alınamazsa hiçbir komut çalışmaz, başarısızlıkta snapshot geri yüklenir.
pub fn run_system_plan_job(desc: String, commands: Vec<PrivCommand>) -> PlanOutcome {
    let steps: Vec<(String, PrivCommand)> = commands
        .into_iter()
        .map(|cmd| (String::new(), cmd))
        .collect();
    let mut ops = |ops: &[Value], timeout: u64| run_priv_ops(ops, timeout, true);
    let mut argv = run_user_argv;
    run_plan_with(
        &desc,
        &steps,
        true,
        600,
        &mut ops,
        &mut argv,
        snapshot::capture_auto,
    )
}

/// Önerileri uygulama işi (snapshot zorunlu; alınamazsa hiçbir komut çalışmaz).
pub fn run_recommendations_job(commands: Vec<PrivCommand>) -> PlanOutcome {
    run_system_plan_job(i18n::tr("Önerileri uygula"), commands)
}

/// Temizlik işinin sonucu.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CleanupOutcome {
    pub cleaned: usize,
    pub freed: u64,
    pub errors: Vec<String>,
}

/// Seçili temizlik hedeflerini yürütür: root hedefleri verilen yürütücüyle,
/// kullanıcı hedeflerini `CleanTarget::clean` ile temizler.
pub fn run_cleanup_with<F>(targets: &[CleanTarget], ops_runner: &mut F) -> CleanupOutcome
where
    F: FnMut(&[Value]) -> Result<(), String>,
{
    let mut out = CleanupOutcome::default();
    for target in targets {
        if target.needs_root {
            if let Some(op) = target.root_op.clone() {
                match ops_runner(&[op]) {
                    Ok(()) => out.cleaned += 1,
                    Err(e) => out.errors.push(format!("{}: {}", target.label, e)),
                }
            } else {
                out.errors
                    .push(format!("{}: {}", target.label, i18n::tr("root op yok")));
            }
            continue;
        }
        let (freed, errors) = target.clean();
        out.freed = out.freed.saturating_add(freed);
        out.cleaned += 1;
        out.errors.extend(errors);
    }
    out
}

/// Temizlik işini gerçek root yürütücüsüyle çalıştırır.
pub fn run_cleanup_job(targets: Vec<CleanTarget>) -> CleanupOutcome {
    let mut ops = |ops: &[Value]| run_priv_ops(ops, 1800, true);
    run_cleanup_with(&targets, &mut ops)
}

/// Servis açma/kapatma işinin sonucu.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ServicesOutcome {
    /// Başarılı olan servis kimlikleri.
    pub ok: Vec<String>,
    /// Başarısız `(servis kimliği, hata)` çiftleri.
    pub failed: Vec<(String, String)>,
}

/// `(servis kimliği, komut)` listesini sırayla yürütür; her servis tek tek
/// denenir, biri hata verse de diğerleri denenmeye devam eder.
pub fn run_service_commands_with<F>(
    commands: &[(String, PrivCommand)],
    ops_runner: &mut F,
) -> ServicesOutcome
where
    F: FnMut(&[Value]) -> Result<(), String>,
{
    let mut out = ServicesOutcome::default();
    for (id, cmd) in commands {
        match ops_runner(&cmd.ops) {
            Ok(()) => out.ok.push(id.clone()),
            Err(e) => out.failed.push((id.clone(), e)),
        }
    }
    out
}

/// Servis işini gerçek root yürütücüsüyle çalıştırır (120 sn, hata olsa bile devam).
pub fn run_services_job(commands: Vec<(String, PrivCommand)>) -> ServicesOutcome {
    let mut ops = |ops: &[Value]| run_priv_ops(ops, 120, false);
    run_service_commands_with(&commands, &mut ops)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::{EnvGuard, TEST_ENV_LOCK};
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU32, Ordering};

    static COUNTER: AtomicU32 = AtomicU32::new(0);

    fn temp_dir(label: &str) -> PathBuf {
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "abrek-bg-ops-{}-{}-{}",
            std::process::id(),
            label,
            id
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn cmd(ops: bool, argv: &[&str]) -> PrivCommand {
        PrivCommand::new(
            argv.iter().map(|s| s.to_string()).collect(),
            if ops {
                vec![serde_json::json!({"op": "test"})]
            } else {
                Vec::new()
            },
        )
    }

    fn empty_snapshot(name: &str) -> Snapshot {
        Snapshot {
            name: name.to_string(),
            cpu_governor: "performance".to_string(),
            swappiness: 10,
            thp: "madvise".to_string(),
            ..Snapshot::default()
        }
    }

    #[test]
    fn steps_run_in_order_and_stop_on_first_error() {
        let steps = vec![
            ("bir".to_string(), cmd(true, &["a"])),
            ("iki".to_string(), cmd(false, &["b"])),
            ("üç".to_string(), cmd(true, &["c"])),
        ];
        let calls = std::cell::RefCell::new(Vec::<String>::new());
        let mut ops = |ops: &[Value], timeout: u64| {
            calls
                .borrow_mut()
                .push(format!("ops{timeout}:{}", ops[0]["op"]));
            Ok(())
        };
        let mut argv = |argv: &[String]| {
            calls.borrow_mut().push(format!("argv:{}", argv.join(" ")));
            Ok(())
        };
        let res = run_steps_with(&steps, &mut ops, &mut argv, 600);
        let calls = calls.into_inner();
        assert!(res.ok);
        assert_eq!(res.done, 3);
        assert_eq!(calls, vec!["ops600:\"test\"", "argv:b", "ops600:\"test\""]);

        // İkinci adım hata verince üçüncü çalışmaz; hata etiketle raporlanır.
        let calls = std::cell::RefCell::new(Vec::<String>::new());
        let mut ops = |_ops: &[Value], _timeout: u64| {
            calls.borrow_mut().push("ops".into());
            Ok(())
        };
        let mut argv = |argv: &[String]| {
            calls.borrow_mut().push(format!("argv:{}", argv.join(" ")));
            if argv == ["b"] {
                Err("reddedildi".into())
            } else {
                Ok(())
            }
        };
        let res = run_steps_with(&steps, &mut ops, &mut argv, 600);
        let calls = calls.into_inner();
        assert!(!res.ok);
        assert_eq!(res.done, 1);
        assert_eq!(res.err, "iki: reddedildi");
        assert_eq!(calls, vec!["ops", "argv:b"]);
    }

    #[test]
    fn plan_sets_last_operation_on_success_and_rolls_back_on_failure() {
        let _lock = TEST_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let tmp = temp_dir("plan");
        let _env = EnvGuard::set(&[(
            "ABREK_STATE_DIR",
            tmp.join("state").to_string_lossy().to_string(),
        )]);
        let steps = vec![("adım".to_string(), cmd(true, &["x"]))];

        // Başarı: snapshot yakalanır, last_operation yazılır.
        let mut ops = |_ops: &[Value], _timeout: u64| Ok(());
        let mut argv = |_argv: &[String]| Ok(());
        let out = run_plan_with(
            "Test işi",
            &steps,
            false,
            600,
            &mut ops,
            &mut argv,
            |_desc| {
                let s = empty_snapshot("auto_test");
                snapshot::save_snapshot(&s)?;
                Ok(s)
            },
        );
        match out {
            PlanOutcome::Ok { done, snapshot } => {
                assert_eq!(done, 1);
                assert_eq!(snapshot.as_deref(), Some("auto_test"));
            }
            other => panic!("beklenmeyen sonuç: {other:?}"),
        }
        let last = snapshot::get_last_operation().expect("son işlem kaydı");
        assert_eq!(last.snapshot, "auto_test");
        assert_eq!(last.description, "Test işi");

        // Başarısızlık: ilk komut hata verir, snapshot geri yüklenir; last_operation korunur.
        snapshot::clear_last_operation();
        let calls = std::cell::RefCell::new(Vec::<String>::new());
        let mut ops = |ops: &[Value], _timeout: u64| {
            let cpus = ops[0].get("cpus").and_then(|v| v.as_str()).unwrap_or("");
            let mut c = calls.borrow_mut();
            c.push(format!("{}:{}", ops[0]["op"], cpus));
            if c.len() == 1 {
                Err("yazma reddedildi".into())
            } else {
                Ok(())
            }
        };
        let mut argv = |_argv: &[String]| Ok(());
        let out = run_plan_with("Test işi", &steps, false, 600, &mut ops, &mut argv, |_| {
            Ok(empty_snapshot("auto_rollback"))
        });
        match out {
            PlanOutcome::Failed {
                done,
                error,
                rollback,
            } => {
                assert_eq!(done, 0);
                assert_eq!(error, "adım: yazma reddedildi");
                let rb = rollback.expect("geri alma sonucu");
                assert!(rb.ok, "geri alma: {rb:?}");
                assert!(rb.done > 0, "geri alma adımı çalışmadı");
            }
            other => panic!("beklenmeyen sonuç: {other:?}"),
        }
        // İlk çağrı uygulama, sonrakiler snapshot geri yükleme adımlarıdır.
        let calls = calls.into_inner();
        assert!(calls.len() >= 2, "çağrılar: {calls:?}");
        assert!(snapshot::get_last_operation().is_none());

        // require_snapshot: snapshot alınamazsa hiçbir komut çalışmaz.
        let mut ops = |_ops: &[Value], _timeout: u64| -> Result<(), String> {
            panic!("komut çalışmamalıydı");
        };
        let err = run_plan_with("Test işi", &steps, true, 600, &mut ops, &mut argv, |_| {
            Err("disk dolu".into())
        });
        assert_eq!(
            err,
            PlanOutcome::SnapshotFailed {
                error: "Snapshot alınamadı: disk dolu".into()
            }
        );
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn system_plan_job_requires_snapshot_before_running_commands() {
        let _lock = TEST_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let tmp = temp_dir("system-snap");
        // Durum dizini yerine normal dosya: snapshot kaydedilemez.
        let blocker = tmp.join("state-file");
        std::fs::write(&blocker, b"x").unwrap();
        let _env = EnvGuard::set(&[("ABREK_STATE_DIR", blocker.to_string_lossy().to_string())]);
        let marker = tmp.join("calisti");
        let cmd = PrivCommand::new(
            vec![
                "/bin/sh".into(),
                "-c".into(),
                format!("echo x > '{}'", marker.display()),
            ],
            Vec::new(),
        );
        let out = run_system_plan_job("Test ayarı".into(), vec![cmd]);
        assert!(
            matches!(out, PlanOutcome::SnapshotFailed { .. }),
            "snapshot alınamazsa komut çalışmamalı: {out:?}"
        );
        assert!(!marker.exists(), "komut snapshot olmadan çalıştı");
        let out = run_recommendations_job(vec![PrivCommand::new(
            vec![
                "/bin/sh".into(),
                "-c".into(),
                format!("echo x > '{}'", marker.display()),
            ],
            Vec::new(),
        )]);
        assert!(
            matches!(out, PlanOutcome::SnapshotFailed { .. }),
            "öneri işi snapshot zorunlu olmalı: {out:?}"
        );
        assert!(!marker.exists());
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn cleanup_runs_root_ops_and_user_clean_and_collects_errors() {
        let tmp = temp_dir("cleanup");
        let victim = tmp.join("cache.bin");
        std::fs::write(&victim, b"0123456789").unwrap();
        let user_target = CleanTarget {
            label: "kullanıcı".into(),
            paths: vec![victim.clone()],
            needs_root: false,
            description: String::new(),
            root_command: None,
            root_op: None,
        };
        let root_ok = CleanTarget {
            label: "root-ok".into(),
            paths: Vec::new(),
            needs_root: true,
            description: String::new(),
            root_command: None,
            root_op: Some(serde_json::json!({"op": "journal"})),
        };
        let root_fail = CleanTarget {
            label: "root-fail".into(),
            paths: Vec::new(),
            needs_root: true,
            description: String::new(),
            root_command: None,
            root_op: Some(serde_json::json!({"op": "bad"})),
        };
        let root_missing = CleanTarget {
            label: "root-yok".into(),
            paths: Vec::new(),
            needs_root: true,
            description: String::new(),
            root_command: None,
            root_op: None,
        };
        let targets = vec![user_target, root_ok, root_fail, root_missing];
        let mut seen: Vec<String> = Vec::new();
        let mut ops = |ops: &[Value]| {
            let op = ops[0]["op"].as_str().unwrap_or("").to_string();
            seen.push(op.clone());
            if op == "bad" {
                Err("reddedildi".into())
            } else {
                Ok(())
            }
        };
        let out = run_cleanup_with(&targets, &mut ops);
        assert_eq!(seen, vec!["journal", "bad"]);
        assert_eq!(out.cleaned, 2, "kullanıcı + root-ok: {out:?}");
        assert_eq!(out.freed, 10);
        assert!(!victim.exists());
        assert!(out
            .errors
            .iter()
            .any(|e| e.contains("root-fail") && e.contains("reddedildi")));
        assert!(out
            .errors
            .iter()
            .any(|e| e.contains("root-yok") && e.contains("root op yok")));
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn services_continue_after_failure_and_report_ids() {
        let commands = vec![
            ("cups".to_string(), cmd(true, &["a"])),
            ("avahi".to_string(), cmd(true, &["b"])),
            ("bluetooth".to_string(), cmd(true, &["c"])),
        ];
        let mut count = 0usize;
        let mut ops = |_ops: &[Value]| {
            count += 1;
            if count == 2 {
                Err("birim yok".into())
            } else {
                Ok(())
            }
        };
        let out = run_service_commands_with(&commands, &mut ops);
        assert_eq!(count, 3, "hata sonrası diğer servisler de denenmeli");
        assert_eq!(out.ok, vec!["cups".to_string(), "bluetooth".to_string()]);
        assert_eq!(
            out.failed,
            vec![("avahi".to_string(), "birim yok".to_string())]
        );
    }
}
