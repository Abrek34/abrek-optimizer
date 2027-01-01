//! 5. aşama — Ayırma (`run`): oyunu geçici systemd kapsamında cpuset'e hapseder.
//!
//! - Oyun normal kullanıcı olarak `systemd-run --user --scope --collect
//!   -p AllowedCPUs=<liste>` içinde çalışır; root işlemi gerekmez.
//! - Kalıcı hiçbir birim/ayar yazılmaz; kapsam komut bitince (veya hata/sinyal
//!   sonrası) otomatik kaldırılır.
//! - CPU seçimi `/sys` topolojisinden türetilir: açık liste verilebilir veya
//!   otomatik modda (a) hibrit CPU'da P çekirdekleri, (b) homojen CPU'da
//!   çekirdeklerin yarısı oyuna, kalanlar ev sahibine ayrılır. SMT kardeşleri
//!   otomatik modda birlikte tutulur; açık listede ayrılırsa uyarı verilir.
//! - cgroup v2 + cpuset denetleyicisi, `systemd-run` ve yeterli systemd sürümü
//!   (AllowedCPUs= için 252+) yoksa plan `applicable: false` olur ve çalıştırma
//!   reddedilir.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::process::Command;

use crate::oyunmodu::discover::SystemRoots;
use crate::oyunmodu::topology::{self, format_cpu_list, CpuTopology};
use crate::oyunmodu::OyunError;

pub const MIN_SYSTEMD_VERSION: u32 = 252;
pub const STAGE: u8 = 5;

fn err<T>(msg: impl Into<String>) -> Result<T, OyunError> {
    Err(OyunError(msg.into()))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CpuChoice {
    Auto,
    Explicit(Vec<u32>),
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct IsolationEnv {
    pub systemd_run: Option<String>,
    pub systemd_version: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CpuPartition {
    pub game_cpus: Vec<u32>,
    pub game_list: String,
    pub housekeeping_cpus: Vec<u32>,
    pub housekeeping_list: String,
    pub notes: Vec<String>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct IsolationPlan {
    pub stage: u8,
    pub game_cpus: Vec<u32>,
    pub game_list: String,
    pub housekeeping_cpus: Vec<u32>,
    pub housekeeping_list: String,
    pub unit_name: String,
    pub argv: Vec<String>,
    pub cgroup_v2: bool,
    pub cpuset_controller: bool,
    pub systemd_run: Option<String>,
    pub systemd_version: Option<u32>,
    pub applicable: bool,
    pub warnings: Vec<String>,
    pub notes: Vec<String>,
}

impl IsolationPlan {
    pub fn to_json_pretty(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_else(|_| "{}".to_string())
    }

    pub fn format_text(&self) -> String {
        let mut out = String::new();
        out.push_str("Oyunmodu 5. Aşama — CPU İzolasyon Planı (salt okunur plan)\n");
        out.push_str(&format!(
            "Oyun CPU'ları: {} ({})\nEv sahibi CPU'lar: {} ({})\n",
            self.game_list,
            format_cpu_list(&self.game_cpus),
            self.housekeeping_list,
            format_cpu_list(&self.housekeeping_cpus)
        ));
        out.push_str(&format!(
            "Birim: {} | systemd-run: {} | systemd sürümü: {}\n",
            self.unit_name,
            self.systemd_run.as_deref().unwrap_or("yok"),
            self.systemd_version
                .map(|v| v.to_string())
                .unwrap_or_else(|| "bilinmiyor".into())
        ));
        out.push_str(&format!(
            "Kontroller: cgroup v2={} cpuset={} | uygulanabilir={}\n",
            if self.cgroup_v2 { "var" } else { "yok" },
            if self.cpuset_controller { "var" } else { "yok" },
            if self.applicable { "evet" } else { "hayır" }
        ));
        out.push_str(&format!("Komut (argv, shell yok): {:?}\n", self.argv));
        out.push_str(
            "Root işlemi yok: komut normal kullanıcı olarak geçici `systemd-run --user --scope` \
             kapsamında çalışır; kalıcı ayar yazılmaz, kapsam komut bitince otomatik kaldırılır.\n",
        );
        if !self.notes.is_empty() {
            out.push_str("Notlar:\n");
            for n in &self.notes {
                out.push_str(&format!("  - {n}\n"));
            }
        }
        if !self.warnings.is_empty() {
            out.push_str("Uyarılar:\n");
            for w in &self.warnings {
                out.push_str(&format!("  - {w}\n"));
            }
        }
        out
    }
}

/// `systemd-run --version` çıktısındaki ana sürüm numarasını ayrıştırır.
pub fn parse_systemd_version(text: &str) -> Option<u32> {
    for token in text.split_whitespace() {
        if let Some(first) = token.chars().next() {
            if first.is_ascii_digit() {
                let digits: String = token.chars().take_while(|c| c.is_ascii_digit()).collect();
                if let Ok(v) = digits.parse::<u32>() {
                    return Some(v);
                }
            }
        }
    }
    None
}

/// Canlı sistemdeki `systemd-run` yolunu ve sürümünü salt okunur sorgular.
pub fn host_env() -> IsolationEnv {
    let systemd_run = which::which("systemd-run")
        .ok()
        .map(|p| p.to_string_lossy().to_string());
    let systemd_version = systemd_run.as_ref().and_then(|_| {
        Command::new("systemd-run")
            .arg("--version")
            .output()
            .ok()
            .filter(|o| o.status.success())
            .and_then(|o| parse_systemd_version(&String::from_utf8_lossy(&o.stdout)))
    });
    IsolationEnv {
        systemd_run,
        systemd_version,
    }
}

fn core_groups(topology: &CpuTopology) -> BTreeMap<(u32, u32), Vec<u32>> {
    let mut groups: BTreeMap<(u32, u32), Vec<u32>> = BTreeMap::new();
    for cpu in &topology.cpus {
        if !cpu.online {
            continue;
        }
        groups
            .entry((cpu.package_id, cpu.core_id))
            .or_default()
            .push(cpu.cpu);
    }
    for cpus in groups.values_mut() {
        cpus.sort_unstable();
        cpus.dedup();
    }
    groups
}

/// CPU topolojisinden oyun/ev sahibi CPU ayrımını üretir (saf; sistem yazmaz).
pub fn partition_cpus(
    topology: &CpuTopology,
    choice: &CpuChoice,
) -> Result<CpuPartition, OyunError> {
    if topology.online_cpus.is_empty() {
        return err("Çevrimiçi CPU bilgisi okunamadı (/sys); izolasyon planı üretilemez.");
    }
    let groups = core_groups(topology);
    if groups.is_empty() {
        return err("CPU çekirdek topolojisi okunamadı (/sys); izole edilecek çekirdek yok.");
    }
    let mut notes = Vec::new();
    let mut warnings = Vec::new();
    let game_cpus: Vec<u32>;

    match choice {
        CpuChoice::Explicit(requested) => {
            let normalized = topology::normalize_online_cpus(requested, &topology.online_cpus)
                .map_err(OyunError)?;
            if normalized.len() == topology.online_cpus.len() {
                return err(
                    "Oyun CPU listesi tüm çevrimiçi CPU'ları kapsıyor; en az bir ev sahibi CPU bırakın.",
                );
            }
            let split_cores: Vec<String> = groups
                .iter()
                .filter_map(|((pkg, core), threads)| {
                    let in_game = threads.iter().filter(|c| normalized.contains(c)).count();
                    if in_game > 0 && in_game < threads.len() {
                        Some(format!(
                            "paket {pkg} çekirdek {core} (CPU {})",
                            format_cpu_list(threads)
                        ))
                    } else {
                        None
                    }
                })
                .collect();
            if !split_cores.is_empty() {
                warnings.push(format!(
                    "SMT kardeşleri ayrılan çekirdek(ler): {}. SMT kardeşlerini birlikte ayırmak ölçüm gürültüsünü azaltır.",
                    split_cores.join("; ")
                ));
            }
            game_cpus = normalized;
            notes.push("CPU ayrımı kullanıcının açık listesine göre yapıldı.".to_string());
        }
        CpuChoice::Auto => {
            let total_cores = groups.len();
            if total_cores < 2 {
                return err(format!(
                    "Otomatik ayırma için en az 2 fiziksel çekirdek gerekir (bulunan: {total_cores}); --cpular ile açık liste verin."
                ));
            }
            let perf_set: BTreeSet<u32> = topology.performance_cpus.iter().copied().collect();
            let perf_cores: Vec<(u32, u32)> = groups
                .iter()
                .filter(|(_, threads)| threads.iter().any(|c| perf_set.contains(c)))
                .map(|(key, _)| *key)
                .collect();
            let selected_keys: Vec<(u32, u32)> = if topology.hybrid
                && !perf_cores.is_empty()
                && perf_cores.len() < total_cores
            {
                notes.push(format!(
                    "Hibrit topoloji: {} P çekirdeği oyuna, {} E çekirdeği ev sahibine ayrıldı.",
                    perf_cores.len(),
                    total_cores - perf_cores.len()
                ));
                perf_cores
            } else {
                let game_core_count = (total_cores / 2).max(1);
                let keys: Vec<(u32, u32)> = groups.keys().take(game_core_count).copied().collect();
                notes.push(format!(
                    "Homojen topoloji: {game_core_count}/{total_cores} fiziksel çekirdek oyuna ayrıldı (otomatik)."
                ));
                keys
            };
            let mut selected = Vec::new();
            for key in &selected_keys {
                if let Some(threads) = groups.get(key) {
                    selected.extend(threads.iter().copied());
                }
            }
            selected.sort_unstable();
            selected.dedup();
            if selected.is_empty() || selected.len() >= topology.online_cpus.len() {
                return err("Otomatik CPU ayrımı geçerli bir oyun/ev sahibi bölmesi üretemedi.");
            }
            if topology.smt_enabled {
                notes.push("SMT kardeşleri otomatik modda birlikte tutuldu.".to_string());
            }
            game_cpus = selected;
        }
    }

    let game_set: BTreeSet<u32> = game_cpus.iter().copied().collect();
    let mut housekeeping: Vec<u32> = topology
        .online_cpus
        .iter()
        .copied()
        .filter(|c| !game_set.contains(c))
        .collect();
    housekeeping.sort_unstable();
    housekeeping.dedup();
    if housekeeping.is_empty() {
        return err("Ev sahibi CPU kalmadı; en az bir CPU oyun dışında bırakılmalı.");
    }
    let game_list = format_cpu_list(&game_cpus);
    let housekeeping_list = format_cpu_list(&housekeeping);
    Ok(CpuPartition {
        game_cpus,
        game_list,
        housekeeping_cpus: housekeeping,
        housekeeping_list,
        notes,
        warnings,
    })
}

fn valid_unit_name(unit: &str) -> bool {
    !unit.is_empty()
        && unit.len() <= 200
        && unit
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':'))
}

/// systemd-run'a verilecek argv'yi üretir; kullanıcı komutu shell'e girmez.
pub fn build_scope_argv(
    systemd_run: &str,
    unit: &str,
    game_list: &str,
    command: &[String],
) -> Vec<String> {
    let mut argv = vec![
        systemd_run.to_string(),
        "--user".to_string(),
        "--scope".to_string(),
        "--quiet".to_string(),
        "--collect".to_string(),
        format!("--unit={unit}"),
        format!("--description=Abrek oyunmodu izolasyonu ({game_list})"),
        "-p".to_string(),
        format!("AllowedCPUs={game_list}"),
        "--".to_string(),
    ];
    argv.extend(command.iter().cloned());
    argv
}

fn generated_unit_name() -> String {
    let stamp = chrono::Utc::now().format("%Y%m%d-%H%M%S").to_string();
    format!("abrek-oyunmodu-{stamp}-{}", std::process::id())
}

/// Komut ve seçim için tam izolasyon planı üretir. `roots` ve `env` dışarıdan
/// verilebilir; canlı sistemde [`SystemRoots::default`] ve [`host_env`] kullanılır.
pub fn plan_isolation_with(
    roots: &SystemRoots,
    env: &IsolationEnv,
    choice: &CpuChoice,
    command: &[String],
    unit_name: &str,
) -> Result<IsolationPlan, OyunError> {
    if command.is_empty() || command[0].is_empty() {
        return err(
            "Çalıştırılacak komut boş (kullanım: oyunmodu run [--cpular LISTE] -- <komut>).",
        );
    }
    if command.iter().any(|arg| arg.contains('\0')) {
        return err("Komut argümanı NUL karakteri içeremez.");
    }
    if !valid_unit_name(unit_name) {
        return err(format!("Geçersiz systemd birim adı: '{unit_name}'."));
    }
    let topology = topology::from_sysfs(&roots.sys);
    let part = partition_cpus(&topology, choice)?;

    let cg_root = roots.sys.join("fs/cgroup");
    let controllers_path = cg_root.join("cgroup.controllers");
    let controllers: Vec<String> = fs::read_to_string(&controllers_path)
        .unwrap_or_default()
        .split_whitespace()
        .map(str::to_string)
        .collect();
    let cgroup_v2 = controllers_path.exists() || cg_root.join("cgroup.procs").exists();
    let cpuset_controller = controllers.iter().any(|c| c == "cpuset");

    let mut warnings = part.warnings;
    let mut notes = part.notes;
    let mut applicable = true;
    if !cgroup_v2 {
        applicable = false;
        warnings.push(
            "cgroup v2 bulunamadı; systemd cpuset izolasyonu bu sistemde kullanılamaz.".to_string(),
        );
    } else if !cpuset_controller {
        applicable = false;
        warnings.push(
            "cgroup v2 cpuset denetleyicisi etkin değil (/sys/fs/cgroup/cgroup.controllers); izolasyon uygulanamaz."
                .to_string(),
        );
    }
    if env.systemd_run.is_none() {
        applicable = false;
        warnings.push("systemd-run bulunamadı; geçici kapsam başlatılamaz.".to_string());
    } else {
        match env.systemd_version {
            Some(v) if v < MIN_SYSTEMD_VERSION => {
                applicable = false;
                warnings.push(format!(
                    "systemd sürümü {v}; AllowedCPUs= için en az {MIN_SYSTEMD_VERSION} gerekir."
                ));
            }
            Some(v) => notes.push(format!("systemd-run sürümü: {v}")),
            None => warnings.push(
                "systemd sürümü tespit edilemedi; AllowedCPUs= desteği çalışma anında doğrulanacak."
                    .to_string(),
            ),
        }
    }
    if cgroup_v2 && cpuset_controller {
        notes.push(
            "cgroup v2 + cpuset denetleyicisi mevcut; geçici kapsam `AllowedCPUs=` ile sınırlanacak."
                .to_string(),
        );
    }
    notes.push(
        "Root işlemi gerekmez: komut normal kullanıcı olarak `systemd-run --user --scope` içinde çalışır."
            .to_string(),
    );
    notes.push(
        "Kalıcı ayar yazılmaz; `--collect` sayesinde kapsam komut bitince otomatik kaldırılır."
            .to_string(),
    );

    let systemd_bin = env
        .systemd_run
        .clone()
        .unwrap_or_else(|| "systemd-run".to_string());
    let argv = build_scope_argv(&systemd_bin, unit_name, &part.game_list, command);

    Ok(IsolationPlan {
        stage: STAGE,
        game_cpus: part.game_cpus,
        game_list: part.game_list,
        housekeeping_cpus: part.housekeeping_cpus,
        housekeeping_list: part.housekeeping_list,
        unit_name: unit_name.to_string(),
        argv,
        cgroup_v2,
        cpuset_controller,
        systemd_run: env.systemd_run.clone(),
        systemd_version: env.systemd_version,
        applicable,
        warnings,
        notes,
    })
}

/// Canlı sistem kökleri ve ortamıyla plan üretir.
pub fn plan_isolation(
    roots: &SystemRoots,
    env: &IsolationEnv,
    choice: &CpuChoice,
    command: &[String],
) -> Result<IsolationPlan, OyunError> {
    plan_isolation_with(roots, env, choice, command, &generated_unit_name())
}

/// Planı verilen yürütücüyle çalıştırır (testlerde sahte yürütücü verilebilir).
pub fn run_plan_with<F>(plan: &IsolationPlan, runner: F) -> Result<i32, OyunError>
where
    F: FnOnce(&[String]) -> Result<i32, String>,
{
    if !plan.applicable {
        return err(format!(
            "İzolasyon bu sistemde uygulanamaz: {}",
            plan.warnings.join("; ")
        ));
    }
    if plan.argv.is_empty() {
        return err("İzolasyon komutu boş.");
    }
    runner(&plan.argv).map_err(|e| OyunError(format!("İzole komut çalıştırılamadı: {e}")))
}

/// POSIX benzeri basit komut satırı ayrıştırıcı: boşlukla ayırır, tek/çift
/// tırnak ve ters bölü kaçışını destekler. Kabuk genişletmesi (boru, değişken,
/// glob, komut ikamesi) **yapmaz**; sonuç doğrudan argv olarak kullanılır.
///
/// Desteklenen kaçışlar: tırnak dışında `\x` → `x`; çift tırnak içinde `\"`,
/// `\\` ve `\$` kendilerini korur, diğer `\x` çifti olduğu gibi kalır. Tek
/// tırnak içinde hiçbir kaçış işlenmez. Boş tırnak (`""` / `''`) boş argüman
/// üretir. Dengesiz tırnak veya sondaki kaçış hata verir.
pub fn split_command_line(input: &str) -> Result<Vec<String>, String> {
    if input.contains('\0') {
        return Err("Komut satırı NUL karakteri içeremez.".to_string());
    }
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut in_token = false;
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            c if c.is_whitespace() => {
                if in_token {
                    tokens.push(std::mem::take(&mut current));
                    in_token = false;
                }
            }
            '\'' => {
                in_token = true;
                let mut closed = false;
                for ch in chars.by_ref() {
                    if ch == '\'' {
                        closed = true;
                        break;
                    }
                    current.push(ch);
                }
                if !closed {
                    return Err("Komut satırında kapanmamış tek tırnak var.".to_string());
                }
            }
            '"' => {
                in_token = true;
                let mut closed = false;
                while let Some(ch) = chars.next() {
                    match ch {
                        '"' => {
                            closed = true;
                            break;
                        }
                        '\\' => match chars.peek().copied() {
                            Some(esc @ ('"' | '\\' | '$')) => {
                                chars.next();
                                current.push(esc);
                            }
                            Some(_) => current.push('\\'),
                            None => {
                                return Err(
                                    "Komut satırı çift tırnak içinde kaçışla bitiyor.".to_string()
                                )
                            }
                        },
                        other => current.push(other),
                    }
                }
                if !closed {
                    return Err("Komut satırında kapanmamış çift tırnak var.".to_string());
                }
            }
            '\\' => match chars.next() {
                Some(esc) => {
                    in_token = true;
                    current.push(esc);
                }
                None => return Err("Komut satırı kaçış karakteriyle bitiyor.".to_string()),
            },
            other => {
                in_token = true;
                current.push(other);
            }
        }
    }
    if in_token {
        tokens.push(current);
    }
    Ok(tokens)
}

/// Üretim yürütücüsü: `systemd-run` sürecini devralınan stdio ile çalıştırır.
pub fn run_argv(argv: &[String]) -> Result<i32, String> {
    if argv.is_empty() {
        return Err("Çalıştırılacak argv boş.".into());
    }
    let status = Command::new(&argv[0])
        .args(&argv[1..])
        .status()
        .map_err(|e| format!("{} başlatılamadı: {e}", argv[0]))?;
    if let Some(code) = status.code() {
        Ok(code)
    } else {
        use std::os::unix::process::ExitStatusExt;
        Ok(128 + status.signal().unwrap_or(0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU32, Ordering};

    static COUNTER: AtomicU32 = AtomicU32::new(0);

    fn temp_dir(label: &str) -> PathBuf {
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "abrek-oyunmodu-isolate-{}-{}-{}",
            std::process::id(),
            label,
            id
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write(path: &Path, text: &str) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, text).unwrap();
    }

    fn add_cpu(sys: &Path, cpu: u32, core: u32, sib: &str, cap: u32) {
        let base = sys.join(format!("devices/system/cpu/cpu{cpu}"));
        write(&base.join("topology/physical_package_id"), "0");
        write(&base.join("topology/core_id"), &core.to_string());
        write(&base.join("topology/thread_siblings_list"), sib);
        write(&base.join("cpu_capacity"), &cap.to_string());
    }

    fn fixture(dir: &Path, smt: bool, hybrid: bool, cpuset: bool) -> SystemRoots {
        let sys = dir.join("sys");
        if smt {
            for core in 0..4u32 {
                for t in 0..2u32 {
                    let cpu = core * 2 + t;
                    let sib = format!("{}-{}", core * 2, core * 2 + 1);
                    add_cpu(&sys, cpu, core, &sib, 1024);
                }
            }
        } else {
            for cpu in 0..8u32 {
                let cap = if hybrid && cpu >= 4 { 700 } else { 1024 };
                add_cpu(&sys, cpu, cpu, &cpu.to_string(), cap);
            }
        }
        write(
            &sys.join("fs/cgroup/cgroup.controllers"),
            if cpuset {
                "cpu cpuset io memory pids"
            } else {
                "cpu io memory pids"
            },
        );
        let etc = dir.join("etc");
        fs::create_dir_all(&etc).unwrap();
        SystemRoots {
            sys,
            proc_root: dir.join("proc"),
            etc,
            host_probes: false,
        }
    }

    fn env_ok() -> IsolationEnv {
        IsolationEnv {
            systemd_run: Some("/usr/bin/systemd-run".into()),
            systemd_version: Some(255),
        }
    }

    fn cmd() -> Vec<String> {
        vec!["oyun".into(), "--arg".into(), "iki kelime".into()]
    }

    #[test]
    fn auto_partition_keeps_smt_siblings_and_splits_half() {
        let tmp = temp_dir("auto-smt");
        let roots = fixture(&tmp, true, false, true);
        let topo = topology::from_sysfs(&roots.sys);
        let part = partition_cpus(&topo, &CpuChoice::Auto).unwrap();
        assert_eq!(part.game_cpus, vec![0, 1, 2, 3]);
        assert_eq!(part.housekeeping_cpus, vec![4, 5, 6, 7]);
        assert_eq!(part.game_list, "0-3");
        assert_eq!(part.housekeeping_list, "4-7");
        assert!(part
            .notes
            .iter()
            .any(|n| n.contains("SMT kardeşleri otomatik modda birlikte")));
        assert!(part.warnings.is_empty());
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn auto_partition_prefers_performance_cores_on_hybrid() {
        let tmp = temp_dir("auto-hybrid");
        let roots = fixture(&tmp, false, true, true);
        let topo = topology::from_sysfs(&roots.sys);
        assert!(topo.hybrid);
        let part = partition_cpus(&topo, &CpuChoice::Auto).unwrap();
        assert_eq!(part.game_cpus, vec![0, 1, 2, 3]);
        assert_eq!(part.housekeeping_cpus, vec![4, 5, 6, 7]);
        assert!(part
            .notes
            .iter()
            .any(|n| n.contains("Hibrit topoloji") && n.contains("P çekirdeği")));
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn explicit_partition_validates_and_warns_on_split_smt() {
        let tmp = temp_dir("explicit");
        let roots = fixture(&tmp, true, false, true);
        let topo = topology::from_sysfs(&roots.sys);
        let part = partition_cpus(&topo, &CpuChoice::Explicit(vec![0, 2])).unwrap();
        assert_eq!(part.game_cpus, vec![0, 2]);
        assert_eq!(part.housekeeping_cpus, vec![1, 3, 4, 5, 6, 7]);
        assert!(part
            .warnings
            .iter()
            .any(|w| w.contains("SMT kardeşleri ayrılan")));

        // Çevrimdışı CPU, tüm CPU'lar ve boş liste reddedilir.
        assert!(partition_cpus(&topo, &CpuChoice::Explicit(vec![99])).is_err());
        assert!(partition_cpus(&topo, &CpuChoice::Explicit(vec![0, 1, 2, 3, 4, 5, 6, 7])).is_err());
        assert!(partition_cpus(&topo, &CpuChoice::Explicit(vec![])).is_err());
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn single_core_auto_is_rejected() {
        let tmp = temp_dir("single");
        let sys = tmp.join("sys");
        add_cpu(&sys, 0, 0, "0-1", 1024);
        add_cpu(&sys, 1, 0, "0-1", 1024);
        let topo = topology::from_sysfs(&sys);
        let err = partition_cpus(&topo, &CpuChoice::Auto).unwrap_err();
        assert!(err.0.contains("en az 2 fiziksel çekirdek"), "{err}");
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn plan_builds_safe_argv_and_checks_requirements() {
        let tmp = temp_dir("plan");
        let roots = fixture(&tmp, false, false, true);
        let plan = plan_isolation_with(
            &roots,
            &env_ok(),
            &CpuChoice::Explicit(vec![2, 3]),
            &cmd(),
            "abrek-oyunmodu-test",
        )
        .unwrap();
        assert_eq!(plan.stage, 5);
        assert!(plan.applicable);
        assert_eq!(plan.game_list, "2-3");
        assert_eq!(plan.housekeeping_list, "0-1,4-7");
        assert_eq!(plan.argv[0], "/usr/bin/systemd-run");
        for expected in [
            "--user",
            "--scope",
            "--quiet",
            "--collect",
            "--unit=abrek-oyunmodu-test",
            "-p",
            "AllowedCPUs=2-3",
            "--",
            "oyun",
            "--arg",
            "iki kelime",
        ] {
            assert!(
                plan.argv.iter().any(|a| a == expected),
                "argv'de {expected:?} yok: {:?}",
                plan.argv
            );
        }
        // Komut argümanları tek tek korunur; shell birleştirmesi yoktur.
        let dash = plan.argv.iter().position(|a| a == "--").unwrap();
        assert_eq!(&plan.argv[dash + 1..], cmd().as_slice());
        let text = plan.format_text();
        assert!(text.contains("Root işlemi yok"), "{text}");
        assert!(text.contains("otomatik kaldırılır"), "{text}");
        let json = plan.to_json_pretty();
        let back: IsolationPlan = serde_json::from_str(&json).unwrap();
        assert_eq!(back.game_list, "2-3");

        // cpuset yok -> uygulanamaz.
        let no_cpuset = fixture(&tmp.join("b"), false, false, false);
        let p = plan_isolation_with(
            &no_cpuset,
            &env_ok(),
            &CpuChoice::Explicit(vec![0]),
            &cmd(),
            "abrek-oyunmodu-test",
        )
        .unwrap();
        assert!(!p.applicable);
        assert!(p.warnings.iter().any(|w| w.contains("cpuset")));
        let calls = std::cell::Cell::new(0);
        let e = run_plan_with(&p, |_| {
            calls.set(calls.get() + 1);
            Ok(0)
        })
        .unwrap_err();
        assert!(e.0.contains("uygulanamaz"), "{e}");
        assert_eq!(calls.get(), 0);

        // Eski systemd / eksik systemd-run -> uygulanamaz.
        let old_env = IsolationEnv {
            systemd_run: Some("/usr/bin/systemd-run".into()),
            systemd_version: Some(250),
        };
        let p_old = plan_isolation_with(
            &roots,
            &old_env,
            &CpuChoice::Explicit(vec![0]),
            &cmd(),
            "abrek-oyunmodu-test",
        )
        .unwrap();
        assert!(!p_old.applicable);
        assert!(p_old.warnings.iter().any(|w| w.contains("252")));
        let none_env = IsolationEnv::default();
        let p_none = plan_isolation_with(
            &roots,
            &none_env,
            &CpuChoice::Explicit(vec![0]),
            &cmd(),
            "abrek-oyunmodu-test",
        )
        .unwrap();
        assert!(!p_none.applicable);
        assert!(p_none.warnings.iter().any(|w| w.contains("systemd-run")));
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn run_plan_passes_argv_and_exit_code_to_runner() {
        let tmp = temp_dir("run");
        let roots = fixture(&tmp, false, false, true);
        let plan = plan_isolation_with(
            &roots,
            &env_ok(),
            &CpuChoice::Explicit(vec![0, 1]),
            &cmd(),
            "abrek-oyunmodu-test",
        )
        .unwrap();
        let mut seen: Vec<String> = Vec::new();
        let code = run_plan_with(&plan, |argv| {
            seen = argv.to_vec();
            Ok(42)
        })
        .unwrap();
        assert_eq!(code, 42);
        assert_eq!(seen, plan.argv);
        let err = run_plan_with(&plan, |_| Err("systemd reddetti".into())).unwrap_err();
        assert!(err.0.contains("systemd reddetti"), "{err}");
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn parse_systemd_version_and_invalid_inputs() {
        assert_eq!(
            parse_systemd_version("systemd 263 (263-2-arch)\n"),
            Some(263)
        );
        assert_eq!(
            parse_systemd_version("systemd 255 (255.4-1ubuntu8)"),
            Some(255)
        );
        assert_eq!(parse_systemd_version("bilinmiyor"), None);

        let tmp = temp_dir("invalid");
        let roots = fixture(&tmp, false, false, true);
        let env = env_ok();
        assert!(plan_isolation_with(
            &roots,
            &env,
            &CpuChoice::Explicit(vec![0]),
            &[],
            "abrek-oyunmodu-test"
        )
        .is_err());
        assert!(plan_isolation_with(
            &roots,
            &env,
            &CpuChoice::Explicit(vec![0]),
            &["komut\0x".into()],
            "abrek-oyunmodu-test"
        )
        .is_err());
        assert!(plan_isolation_with(
            &roots,
            &env,
            &CpuChoice::Explicit(vec![0]),
            &cmd(),
            "geçersiz birim adı"
        )
        .is_err());
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn split_command_line_handles_quotes_escapes_and_rejects_unbalanced() {
        assert_eq!(
            split_command_line("  cs2 -novid   +fps_max 300 ").unwrap(),
            vec!["cs2", "-novid", "+fps_max", "300"]
        );
        assert_eq!(
            split_command_line(r#"/bin/sh -c "echo hello world" 'tek bosluk'"#).unwrap(),
            vec!["/bin/sh", "-c", "echo hello world", "tek bosluk"]
        );
        assert_eq!(
            split_command_line(r#"oyun --baslik="A B" bos\ luk "" ''"#).unwrap(),
            vec!["oyun", "--baslik=A B", "bos luk", "", ""]
        );
        // Kabuk işleci yorumlanmaz; argv'de düz metin olarak kalır.
        assert_eq!(
            split_command_line("echo a | b").unwrap(),
            vec!["echo", "a", "|", "b"]
        );
        // Çift tırnak içinde bilinmeyen kaçış korunur, \$ ve \" çözülür.
        assert_eq!(
            split_command_line(r#""a\nb" "x\"y" "p\$q""#).unwrap(),
            vec![r"a\nb", "x\"y", "p$q"]
        );
        assert!(split_command_line("echo 'açık").is_err());
        assert!(split_command_line("echo \"açık").is_err());
        assert!(split_command_line("echo son\\").is_err());
        assert!(split_command_line("echo \0x").is_err());
        assert!(split_command_line("   ").unwrap().is_empty());
    }
}
