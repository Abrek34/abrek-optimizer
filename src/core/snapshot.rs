//! Sistem durumu anlık görüntüsü (snapshot) ve geri yükleme.
//!
//! Optimizasyon uygulamadan önce mevcut ayarları kaydeder; geri yükleme
//! komutları üreterek kullanıcıyı uygulama öncesi duruma döndürür.
//!
//! Kaydedilen alanlar:
//!   - CPU governor, EPP, güç profili (PPD)
//!   - Swappiness, THP, vm.max_map_count
//!   - TCP congestion control, default qdisc
//!   - scx scheduler (çalışan)
//!   - AMD GPU performans seviyesi (okunabiliyorsa)
//!   - KWin AllowTearing, LatencyPolicy (KDE ise)
//!   - Abrek sysctl konfigürasyonu (içerik)
//!   - zram durumu (aktif/pasif)
//!
//! Ayrıca otomatik snapshot, "son işlemi geri al" kaydı ve önce/sonra farkı
//! hesaplama yardımcılarını içerir.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use crate::core::gameopt::{self, Status};
use crate::core::paths;
use crate::core::privops::PrivCommand;

pub const AUTO_KEEP: usize = 15;

/// Geri yükleme kategorileri (kısmi geri yükleme için).
pub const RESTORE_CATEGORIES: &[&str] = &[
    "governor",
    "epp",
    "power_profile",
    "swappiness",
    "thp",
    "max_map_count",
    "tcp",
    "amd_gpu",
    "x3d",
    "scx",
    "kwin",
    "sysctl_conf",
    "zram",
    "pipewire_rt",
];

pub const SYSCTL_CONF: &str = "/etc/sysctl.d/99-abrekoptimizer.conf";
pub const SYSCTL_BAK: &str = "/etc/sysctl.d/99-abrekoptimizer.bak";
pub const SCX_LOADER_CONF: &str = "/etc/scx_loader.toml";
pub const ZRAM_GENERATOR_CONF: &str = "/etc/systemd/zram-generator.conf";
pub const PIPEWIRE_RT_CONF: &str = "/etc/security/limits.d/95-pipewire-rt.conf";

/// Test ve fikstür kökü: `ABREK_ETC_ROOT` verildiğinde yönetilen sistem
/// yapılandırma dosyaları bu kök altından okunur. Gerçek çalışmada boştur.
fn managed_path(real: &str) -> PathBuf {
    match std::env::var_os("ABREK_ETC_ROOT").filter(|v| !v.is_empty()) {
        Some(root) => Path::new(&root).join(real.trim_start_matches('/')),
        None => PathBuf::from(real),
    }
}

/// Yönetilen bir yapılandırma dosyasını okur. `Ok(None)` = dosya yok;
/// okuma hatası yokluk sayılmaz (yanlış geri yüklemeyi önlemek için hata döner).
fn read_optional_config(real: &str) -> Result<Option<String>, String> {
    let path = managed_path(real);
    match fs::read_to_string(&path) {
        Ok(content) => Ok(Some(content)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("{} okunamadı: {}", path.display(), e)),
    }
}

fn now_secs() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

fn default_now() -> f64 {
    now_secs()
}

fn default_swappiness() -> i32 {
    60
}

fn default_thp() -> String {
    "madvise".to_string()
}

fn default_max_map_count() -> i64 {
    65530
}

fn default_tcp_cc() -> String {
    "cubic".to_string()
}

fn default_tcp_qdisc() -> String {
    "fq_codel".to_string()
}

/// `kwin_allow_tearing` eski Rust snapshot'larında bool, Python'da string tutulur.
fn de_string_or_bool<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: Deserializer<'de>,
{
    let v = Option::<Value>::deserialize(deserializer)?;
    Ok(match v {
        Some(Value::String(s)) => s,
        Some(Value::Bool(b)) => b.to_string(),
        Some(Value::Null) | None => String::new(),
        Some(other) => other.to_string(),
    })
}

/// Uygulama öncesi sistem durumunu temsil eder.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Snapshot {
    pub name: String,
    #[serde(default = "default_now")]
    pub created_at: f64,
    // CPU & güç
    #[serde(default, alias = "governor")]
    pub cpu_governor: String,
    #[serde(default)]
    pub epp: String,
    #[serde(default)]
    pub power_profile: String,
    // Bellek
    #[serde(default = "default_swappiness")]
    pub swappiness: i32,
    #[serde(default = "default_thp")]
    pub thp: String,
    #[serde(default = "default_max_map_count")]
    pub vm_max_map_count: i64,
    // Ağ
    #[serde(default = "default_tcp_cc")]
    pub tcp_cc: String,
    #[serde(default = "default_tcp_qdisc")]
    pub tcp_qdisc: String,
    // Scheduler
    #[serde(default)]
    pub scx_running: String,
    /// Uygulama öncesinde scx_loader.service kalıcı olarak etkin miydi?
    /// Eski snapshot'larda alan yoktur (`None`): eski davranış korunur.
    #[serde(default)]
    pub scx_loader_enabled: Option<bool>,
    // GPU / KWin
    #[serde(default)]
    pub amd_gpu_level: String,
    #[serde(default)]
    pub x3d_mode: String,
    #[serde(default)]
    pub x3d_path: String,
    #[serde(default, deserialize_with = "de_string_or_bool")]
    pub kwin_allow_tearing: String,
    #[serde(default)]
    pub kwin_latency_policy: String,
    // sysctl abrek config
    #[serde(default)]
    pub abrek_sysctl_conf: String,
    #[serde(default)]
    pub abrek_sysctl_bak: String,
    // Yönetilen sistem yapılandırmaları: None = dosya yoktu, Some = içerik.
    // Eski snapshot'larda `config_captured` false olduğundan bu alanlar
    // yakalanmamış sayılır ve dosya silme/üzerine yazma denenmez.
    #[serde(default)]
    pub config_captured: bool,
    #[serde(default)]
    pub scx_loader_conf: Option<String>,
    #[serde(default)]
    pub zram_generator_conf: Option<String>,
    #[serde(default)]
    pub pipewire_rt_conf: Option<String>,
    // zram
    #[serde(default)]
    pub zram_active: bool,
    // meta
    #[serde(default)]
    pub kernel: String,
    #[serde(default)]
    pub notes: String,
}

impl Default for Snapshot {
    fn default() -> Self {
        Self {
            name: String::new(),
            created_at: 0.0,
            cpu_governor: String::new(),
            epp: String::new(),
            power_profile: String::new(),
            swappiness: default_swappiness(),
            thp: default_thp(),
            vm_max_map_count: default_max_map_count(),
            tcp_cc: default_tcp_cc(),
            tcp_qdisc: default_tcp_qdisc(),
            scx_running: String::new(),
            scx_loader_enabled: None,
            amd_gpu_level: String::new(),
            x3d_mode: String::new(),
            x3d_path: String::new(),
            kwin_allow_tearing: String::new(),
            kwin_latency_policy: String::new(),
            abrek_sysctl_conf: String::new(),
            abrek_sysctl_bak: String::new(),
            config_captured: false,
            scx_loader_conf: None,
            zram_generator_conf: None,
            pipewire_rt_conf: None,
            zram_active: false,
            kernel: String::new(),
            notes: String::new(),
        }
    }
}

pub fn state_dir() -> PathBuf {
    paths::state_dir()
}

pub fn snapshots_dir() -> PathBuf {
    state_dir().join("snapshots")
}

pub fn last_operation_file() -> PathBuf {
    state_dir().join("last_operation.json")
}

fn sanitize(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

fn snapshot_path(name: &str) -> PathBuf {
    snapshots_dir().join(format!("{}.json", sanitize(name)))
}

/// KWin/LatencyPolicy gibi kwinrc değerlerini okur (kreadconfig6/5).
fn read_kwin_value(key: &str) -> String {
    let tool = if which::which("kreadconfig6").is_ok() {
        "kreadconfig6"
    } else {
        "kreadconfig5"
    };
    std::process::Command::new(tool)
        .args(["--file", "kwinrc", "--group", "Compositing", "--key", key])
        .env("LC_ALL", "C")
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}

/// `systemctl is-enabled scx_loader.service` sonucunu okur. Servis yoksa veya
/// systemctl çalıştırılamıyorsa `None` döner (bilinmiyor; geri yüklemede eski
/// davranış uygulanır).
fn detect_scx_loader_enabled() -> Option<bool> {
    let out = std::process::Command::new("systemctl")
        .args(["is-enabled", "scx_loader.service"])
        .env("LC_ALL", "C")
        .output()
        .ok()?;
    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if s.is_empty() {
        None
    } else {
        Some(s == "enabled" || s == "enabled-runtime")
    }
}

/// Mevcut sistem durumunu yakala ve diske kaydet. `name` boşsa zaman damgası kullanılır.
pub fn capture(name: &str) -> Result<Snapshot, String> {
    capture_with_notes(name, "")
}

pub fn capture_with_notes(name: &str, notes: &str) -> Result<Snapshot, String> {
    let name = if name.is_empty() {
        chrono::Local::now()
            .format("snapshot_%Y%m%d_%H%M%S")
            .to_string()
    } else {
        name.to_string()
    };
    let st = gameopt::read_status();
    let mut snap = Snapshot {
        name,
        created_at: now_secs(),
        cpu_governor: st.cpu_governor.clone(),
        epp: st.epp.clone(),
        power_profile: st.power_profile.clone(),
        swappiness: st.swappiness,
        thp: st.thp.clone(),
        vm_max_map_count: st.vm_max_map_count,
        tcp_cc: st.tcp_cc.clone(),
        tcp_qdisc: st.tcp_qdisc.clone(),
        scx_running: st.scx_running.clone(),
        scx_loader_enabled: detect_scx_loader_enabled(),
        amd_gpu_level: st.amd_gpu_level.clone(),
        x3d_mode: st.amd_x3d_mode.clone(),
        x3d_path: st.amd_x3d_path.clone(),
        kwin_allow_tearing: String::new(),
        kwin_latency_policy: String::new(),
        abrek_sysctl_conf: String::new(),
        abrek_sysctl_bak: String::new(),
        config_captured: false,
        scx_loader_conf: None,
        zram_generator_conf: None,
        pipewire_rt_conf: None,
        zram_active: st.zram_active,
        kernel: st.kernel.clone(),
        notes: notes.to_string(),
    };
    // KWin ayarlarını oku (varsa)
    snap.kwin_allow_tearing = read_kwin_value("AllowTearing");
    snap.kwin_latency_policy = read_kwin_value("LatencyPolicy");

    // Abrek sysctl dosyaları ve yönetilen sistem yapılandırmaları: içerik ve
    // dosyanın var olup olmadığı birebir kaydedilir. Okuma hatası snapshot'ı
    // başarısız kılar; böylece geri alma yanlışlıkla dosya silemez.
    snap.abrek_sysctl_conf = read_optional_config(SYSCTL_CONF)?.unwrap_or_default();
    snap.abrek_sysctl_bak = read_optional_config(SYSCTL_BAK)?.unwrap_or_default();
    snap.scx_loader_conf = read_optional_config(SCX_LOADER_CONF)?;
    snap.zram_generator_conf = read_optional_config(ZRAM_GENERATOR_CONF)?;
    snap.pipewire_rt_conf = read_optional_config(PIPEWIRE_RT_CONF)?;
    snap.config_captured = true;

    save_snapshot(&snap)?;
    Ok(snap)
}

fn unique_auto_name(prefix: &str) -> String {
    let base = chrono::Local::now()
        .format(&format!("{}_%Y%m%d_%H%M%S", prefix))
        .to_string();
    let mut name = base.clone();
    let mut n = 2;
    while snapshot_path(&name).exists() {
        name = format!("{}_{}", base, n);
        n += 1;
    }
    name
}

/// En yeni `keep` otomatik snapshot dışındakileri siler; silinen adları döner.
pub fn prune_auto(keep: usize) -> Vec<String> {
    let autos: Vec<Snapshot> = list_snapshots()
        .into_iter()
        .filter(|s| s.name.starts_with("auto_"))
        .collect();
    let mut removed = Vec::new();
    if keep >= autos.len() {
        return removed;
    }
    for s in &autos[keep..] {
        if delete_snapshot(&s.name).is_ok() {
            removed.push(s.name.clone());
        }
    }
    removed
}

/// İşlem öncesi otomatik snapshot alır ve eski otomatikleri budar.
pub fn capture_auto(description: &str) -> Result<Snapshot, String> {
    let notes = if description.is_empty() {
        "Otomatik snapshot".to_string()
    } else {
        format!("Otomatik snapshot: {}", description)
    };
    let snap = capture_with_notes(&unique_auto_name("auto"), &notes)?;
    prune_auto(AUTO_KEEP);
    Ok(snap)
}

/// Snapshot'ı diske kaydet.
pub fn save_snapshot(s: &Snapshot) -> Result<PathBuf, String> {
    fs::create_dir_all(snapshots_dir()).map_err(|e| e.to_string())?;
    let path = snapshot_path(&s.name);
    let text = serde_json::to_string_pretty(s).map_err(|e| e.to_string())?;
    fs::write(&path, text).map_err(|e| e.to_string())?;
    Ok(path)
}

/// İsme göre snapshot yükle.
pub fn load(name: &str) -> Option<Snapshot> {
    let path = snapshot_path(name);
    let text = fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

pub fn load_snapshot(name: &str) -> Result<Snapshot, String> {
    let path = snapshot_path(name);
    let text = fs::read_to_string(&path).map_err(|e| e.to_string())?;
    serde_json::from_str(&text).map_err(|e| e.to_string())
}

/// Mevcut snapshot'ları (en yeni önce) döner.
pub fn list_snapshots() -> Vec<Snapshot> {
    let dir = snapshots_dir();
    let rd = match fs::read_dir(&dir) {
        Ok(r) => r,
        Err(_) => return Vec::new(),
    };
    let mut found: Vec<(f64, String, Snapshot)> = Vec::new();
    for entry in rd.flatten() {
        let p = entry.path();
        if p.extension().and_then(|s| s.to_str()) != Some("json") {
            continue;
        }
        let mtime = fs::metadata(&p)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs_f64())
            .unwrap_or(0.0);
        if let Ok(text) = fs::read_to_string(&p) {
            if let Ok(s) = serde_json::from_str::<Snapshot>(&text) {
                let fname = p
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                found.push((mtime, fname, s));
            }
        }
    }
    found.sort_by(|a, b| {
        b.0.partial_cmp(&a.0)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| b.1.cmp(&a.1))
    });
    found.into_iter().map(|(_, _, s)| s).collect()
}

/// Snapshot dosyasını sil.
pub fn delete_snapshot(name: &str) -> Result<(), String> {
    let path = snapshot_path(name);
    if path.exists() {
        fs::remove_file(path).map_err(|e| e.to_string())
    } else {
        Err("Snapshot bulunamadı.".to_string())
    }
}

// ---------------------------------------------------------------------------
// "Son işlemi geri al" durumu
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LastOperation {
    pub snapshot: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub ts: f64,
}

/// Son değişiklik öncesi alınan snapshot'ı geri alma için kaydeder.
pub fn set_last_operation(snapshot_name: &str, description: &str) {
    if let Some(parent) = last_operation_file().parent() {
        let _ = fs::create_dir_all(parent);
    }
    let op = LastOperation {
        snapshot: snapshot_name.to_string(),
        description: description.to_string(),
        ts: now_secs(),
    };
    if let Ok(text) = serde_json::to_string(&op) {
        let _ = fs::write(last_operation_file(), text);
    }
}

/// Kayıtlı son işlemi döner; snapshot hâlâ mevcut değilse `None`.
pub fn get_last_operation() -> Option<LastOperation> {
    let text = fs::read_to_string(last_operation_file()).ok()?;
    let op: LastOperation = serde_json::from_str(&text).ok()?;
    if op.snapshot.is_empty() || load(&op.snapshot).is_none() {
        return None;
    }
    Some(op)
}

pub fn clear_last_operation() {
    let _ = fs::remove_file(last_operation_file());
}

// ---------------------------------------------------------------------------
// Önce / sonra farkı
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffItem {
    pub key: String,
    pub label: String,
    pub before: String,
    pub after: String,
}

const DIFF_FIELDS: &[(&str, &str)] = &[
    ("cpu_governor", "CPU governor"),
    ("epp", "AMD EPP"),
    ("power_profile", "Güç profili (PPD)"),
    ("swappiness", "Swappiness"),
    ("thp", "Transparent Hugepage"),
    ("vm_max_map_count", "vm.max_map_count"),
    ("tcp_cc", "TCP congestion"),
    ("tcp_qdisc", "TCP qdisc"),
    ("scx_running", "SCX scheduler"),
    ("amd_gpu_level", "AMD GPU performans seviyesi"),
    ("x3d_mode", "AMD 3D V-Cache"),
    ("kwin_allow_tearing", "KWin AllowTearing"),
    ("kwin_latency_policy", "KWin LatencyPolicy"),
    ("zram_active", "zram"),
];

fn diff_value(snap: &Snapshot, key: &str) -> String {
    match key {
        "zram_active" => {
            if snap.zram_active {
                "aktif".to_string()
            } else {
                "kapalı".to_string()
            }
        }
        "scx_running" => {
            let base = gameopt::scx_basename(&snap.scx_running);
            if base.is_empty() {
                "kapalı".to_string()
            } else {
                base
            }
        }
        "amd_gpu_level" => {
            if snap.amd_gpu_level.is_empty() {
                "bilinmiyor".to_string()
            } else {
                snap.amd_gpu_level.clone()
            }
        }
        "kwin_allow_tearing" => {
            let s = snap.kwin_allow_tearing.trim().to_lowercase();
            if s == "true" || s == "false" {
                s
            } else {
                "bilinmiyor".to_string()
            }
        }
        "cpu_governor" => snap.cpu_governor.clone(),
        "epp" => snap.epp.clone(),
        "power_profile" => snap.power_profile.clone(),
        "swappiness" => snap.swappiness.to_string(),
        "thp" => snap.thp.clone(),
        "vm_max_map_count" => snap.vm_max_map_count.to_string(),
        "tcp_cc" => snap.tcp_cc.clone(),
        "tcp_qdisc" => snap.tcp_qdisc.clone(),
        "x3d_mode" => snap.x3d_mode.clone(),
        "kwin_latency_policy" => snap.kwin_latency_policy.clone(),
        _ => String::new(),
    }
}

/// Status nesnesini karşılaştırma için hafif bir snapshot'a çevirir.
pub fn snapshot_from_status(st: &Status, name: &str) -> Snapshot {
    Snapshot {
        name: name.to_string(),
        created_at: now_secs(),
        cpu_governor: st.cpu_governor.clone(),
        epp: st.epp.clone(),
        power_profile: st.power_profile.clone(),
        swappiness: st.swappiness,
        thp: st.thp.clone(),
        vm_max_map_count: st.vm_max_map_count,
        tcp_cc: st.tcp_cc.clone(),
        tcp_qdisc: st.tcp_qdisc.clone(),
        scx_running: st.scx_running.clone(),
        amd_gpu_level: st.amd_gpu_level.clone(),
        x3d_mode: st.amd_x3d_mode.clone(),
        x3d_path: st.amd_x3d_path.clone(),
        zram_active: st.zram_active,
        ..Snapshot::default()
    }
}

/// İki snapshot arasındaki anlamlı değişiklikleri döner.
pub fn diff_snapshots(before: &Snapshot, after: &Snapshot) -> Vec<DiffItem> {
    let mut out = Vec::new();
    for (key, label) in DIFF_FIELDS {
        let a = diff_value(before, key);
        let b = diff_value(after, key);
        if a != b {
            out.push(DiffItem {
                key: (*key).to_string(),
                label: (*label).to_string(),
                before: a,
                after: b,
            });
        }
    }
    out
}

/// Snapshot ile yeni okunan sistem durumu arasındaki farkı döner.
pub fn diff_from_status(before: &Snapshot, st: &Status) -> Vec<DiffItem> {
    diff_snapshots(before, &snapshot_from_status(st, "_status"))
}

pub fn format_diff(items: &[DiffItem]) -> String {
    items
        .iter()
        .map(|it| format!("{}: {} → {}", it.label, it.before, it.after))
        .collect::<Vec<_>>()
        .join("\n")
}

// ---------------------------------------------------------------------------
// Geri yükleme komutları
// ---------------------------------------------------------------------------

fn shlex_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\"'\"'"))
}

fn sysctl_restore_command(snap: &Snapshot) -> PrivCommand {
    let mut script =
        "sudo rm -f /etc/sysctl.d/99-abrekoptimizer.conf /etc/sysctl.d/99-abrekoptimizer.bak\n"
            .to_string();
    if !snap.abrek_sysctl_conf.is_empty() {
        script.push_str(&format!(
            "printf '%s' {} | sudo tee /etc/sysctl.d/99-abrekoptimizer.conf >/dev/null\n",
            shlex_quote(&snap.abrek_sysctl_conf)
        ));
    }
    if !snap.abrek_sysctl_bak.is_empty() {
        script.push_str(&format!(
            "printf '%s' {} | sudo tee /etc/sysctl.d/99-abrekoptimizer.bak >/dev/null\n",
            shlex_quote(&snap.abrek_sysctl_bak)
        ));
    }
    if !snap.abrek_sysctl_conf.is_empty() || !snap.abrek_sysctl_bak.is_empty() {
        script.push_str("sudo sysctl --system >/dev/null 2>&1 || true\n");
    }
    let conf = if snap.abrek_sysctl_conf.is_empty() {
        Value::Null
    } else {
        Value::String(snap.abrek_sysctl_conf.clone())
    };
    let bak = if snap.abrek_sysctl_bak.is_empty() {
        Value::Null
    } else {
        Value::String(snap.abrek_sysctl_bak.clone())
    };
    PrivCommand::new(
        vec!["bash".to_string(), "-lc".to_string(), script],
        vec![serde_json::json!({
            "op": "sysctl_restore_files",
            "conf": conf,
            "bak": bak,
        })],
    )
}

/// Snapshot'tan geri yükleme komutları üret.
///
/// `include` verilirse yalnızca o kategoriler üretilir (oyun sarmalayıcısının
/// oturum sonu geri yüklemesi gibi kısmi geri yüklemeler için).
pub fn restore_commands(snap: &Snapshot, include: Option<&[&str]>) -> Vec<PrivCommand> {
    let has = |cat: &str| match include {
        None => RESTORE_CATEGORIES.contains(&cat),
        Some(cats) => cats.contains(&cat),
    };
    let mut cmds: Vec<PrivCommand> = Vec::new();

    // CPU governor
    if has("governor") && !snap.cpu_governor.is_empty() {
        cmds.push(gameopt::cmd_set_governor(&snap.cpu_governor));
    }
    // EPP
    if has("epp") && !snap.epp.is_empty() {
        cmds.push(gameopt::cmd_set_epp(&snap.epp));
    }
    // Power profile
    if has("power_profile") && !snap.power_profile.is_empty() {
        cmds.push(gameopt::cmd_power_profile(&snap.power_profile));
    }
    // Swappiness
    if has("swappiness") {
        cmds.push(gameopt::cmd_set_swappiness(snap.swappiness, true));
    }
    // THP
    if has("thp") && !snap.thp.is_empty() {
        cmds.push(gameopt::cmd_set_thp(&snap.thp));
    }
    // vm.max_map_count (kaydedilen değer varsa her zaman geri yükle)
    if has("max_map_count") && snap.vm_max_map_count != 0 {
        cmds.push(gameopt::cmd_sysctl(
            &[("vm.max_map_count", &snap.vm_max_map_count.to_string())],
            true,
        ));
    }
    // TCP congestion + qdisc
    if has("tcp") && !snap.tcp_cc.is_empty() && (snap.tcp_cc != "bbr" || snap.tcp_qdisc != "fq") {
        cmds.push(gameopt::cmd_sysctl(
            &[
                ("net.ipv4.tcp_congestion_control", &snap.tcp_cc),
                ("net.core.default_qdisc", &snap.tcp_qdisc),
            ],
            true,
        ));
    }
    // AMD GPU performans seviyesi
    if has("amd_gpu")
        && !snap.amd_gpu_level.is_empty()
        && gameopt::safe_word(&snap.amd_gpu_level, r"[A-Za-z0-9_-]+").is_ok()
    {
        cmds.push(gameopt::cmd_amd_gpu_perf_level(&snap.amd_gpu_level));
    }
    // AMD 3D V-Cache
    if has("x3d")
        && !snap.x3d_mode.is_empty()
        && gameopt::safe_word(&snap.x3d_mode, r"[A-Za-z0-9_-]+").is_ok()
    {
        cmds.push(gameopt::cmd_amd_x3d_mode(&snap.x3d_mode, &snap.x3d_path));
    }
    // scx scheduler geri yükleme — önce özgün /etc/scx_loader.toml içeriği
    // (yoksa kaldırma), ardından servis durumu. Eski snapshot'larda config
    // yakalanmadığı için eski davranışa düşülür.
    if has("scx") {
        if snap.config_captured {
            cmds.push(gameopt::cmd_restore_config(
                "scx_loader",
                snap.scx_loader_conf.as_deref(),
            ));
        }
        if !snap.scx_running.is_empty() && !gameopt::scx_basename(&snap.scx_running).is_empty() {
            if snap.config_captured {
                cmds.push(gameopt::cmd_scx_restart_with(snap.scx_loader_enabled));
            } else {
                let base = gameopt::scx_basename(&snap.scx_running);
                cmds.push(gameopt::cmd_scx_set_scheduler(
                    &format!("scx_{}", base),
                    "gaming",
                ));
            }
        } else if snap.config_captured {
            cmds.push(gameopt::cmd_scx_stop_with(snap.scx_loader_enabled));
        } else {
            cmds.push(gameopt::cmd_scx_stop());
        }
    }
    // KWin AllowTearing
    if has("kwin") && !snap.kwin_allow_tearing.is_empty() {
        let val = snap.kwin_allow_tearing.eq_ignore_ascii_case("true");
        cmds.push(gameopt::cmd_kwin_allow_tearing(val));
    }
    // KWin LatencyPolicy
    if has("kwin")
        && !snap.kwin_latency_policy.is_empty()
        && gameopt::safe_word(&snap.kwin_latency_policy, r"[A-Za-z0-9_-]+").is_ok()
    {
        cmds.push(gameopt::cmd_kwin_latency_policy(&snap.kwin_latency_policy));
    }
    // Abrek sysctl config geri yükle — snapshot'ta dosya yoksa (ikisi de boşsa)
    // sonradan oluşturulmuş Abrek sysctl dosyalarını kaldır.
    if has("sysctl_conf") {
        cmds.push(sysctl_restore_command(snap));
    }
    // zram-generator yapılandırması (içerik veya yokluk birebir)
    if has("zram") && snap.config_captured {
        cmds.push(gameopt::cmd_restore_config(
            "zram_generator",
            snap.zram_generator_conf.as_deref(),
        ));
    }
    // PipeWire RT limitleri
    if has("pipewire_rt") && snap.config_captured {
        cmds.push(gameopt::cmd_restore_config(
            "pipewire_rt",
            snap.pipewire_rt_conf.as_deref(),
        ));
    }
    cmds
}

fn restore_label(cmd: &PrivCommand) -> String {
    if let Some(op) = cmd.ops.first() {
        let name = op.get("op").and_then(|v| v.as_str()).unwrap_or("");
        if name == "sysctl" {
            if let Some(values) = op.get("values").and_then(|v| v.as_object()) {
                if values.contains_key("vm.swappiness") {
                    return "Swappiness".to_string();
                }
                if values.contains_key("vm.max_map_count") {
                    return "vm.max_map_count".to_string();
                }
                if values.contains_key("net.ipv4.tcp_congestion_control") {
                    return "TCP BBR + qdisc".to_string();
                }
            }
        }
        let label = match name {
            "governor" => "CPU governor",
            "epp" => "AMD EPP",
            "sysctl" => "sysctl",
            "thp" => "Transparent Hugepage",
            "scx_set" | "scx_stop" | "scx_restart" => "SCX scheduler",
            "amd_gpu_level" => "AMD GPU performans seviyesi",
            "x3d" => "AMD 3D V-Cache",
            "sysctl_restore_files" => "Abrek sysctl dosyaları",
            "config_restore" => match op.get("file").and_then(|v| v.as_str()).unwrap_or("") {
                "scx_loader" => "SCX yapılandırması",
                "zram_generator" => "zram yapılandırması",
                "pipewire_rt" => "PipeWire RT yapılandırması",
                _ => "Sistem yapılandırması",
            },
            other => {
                if other.is_empty() {
                    "Ayarlar"
                } else {
                    return other.to_string();
                }
            }
        };
        return label.to_string();
    }
    let flat = cmd.argv.join(" ");
    if flat.contains("powerprofilesctl") {
        return "Güç profili (PPD)".to_string();
    }
    if flat.contains("kwriteconfig") || flat.contains("qdbus") {
        return "KWin ayarları".to_string();
    }
    "Ayarlar".to_string()
}

/// Geri yükleme komutlarını (etiket, komut) çiftleri olarak döner.
pub fn restore_steps(snap: &Snapshot, include: Option<&[&str]>) -> Vec<(String, PrivCommand)> {
    restore_commands(snap, include)
        .into_iter()
        .map(|c| (restore_label(&c), c))
        .collect()
}

/// Geri yükleme komutlarını tek bir bash zincirine çevir (terminal için).
pub fn restore_command_chain(snap: &Snapshot) -> Vec<String> {
    let parts: Vec<String> = restore_commands(snap, None)
        .iter()
        .map(|c| {
            c.argv
                .iter()
                .map(|a| shlex_quote(a))
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect();
    if parts.is_empty() {
        vec!["true".to_string()]
    } else {
        vec!["bash".to_string(), "-lc".to_string(), parts.join(" ; ")]
    }
}

/// Snapshot'ı okunabilir metin olarak formatla.
pub fn format_snapshot(snap: &Snapshot) -> String {
    let ts = chrono::DateTime::<chrono::Local>::from(
        UNIX_EPOCH + std::time::Duration::from_secs_f64(snap.created_at.max(0.0)),
    )
    .format("%Y-%m-%d %H:%M:%S")
    .to_string();
    let mut lines = vec![
        format!("Snapshot: {}", snap.name),
        format!("Tarih: {}", ts),
        format!("Kernel: {}", snap.kernel),
        format!("Governor: {}", snap.cpu_governor),
        format!(
            "EPP: {}",
            if snap.epp.is_empty() {
                "(yok)"
            } else {
                &snap.epp
            }
        ),
        format!(
            "Power profile: {}",
            if snap.power_profile.is_empty() {
                "(yok)"
            } else {
                &snap.power_profile
            }
        ),
        format!("Swappiness: {}", snap.swappiness),
        format!("THP: {}", snap.thp),
        format!("vm.max_map_count: {}", snap.vm_max_map_count),
        format!("TCP: {} / {}", snap.tcp_cc, snap.tcp_qdisc),
        format!(
            "SCX: {}",
            if snap.scx_running.is_empty() {
                "(kapalı)"
            } else {
                &snap.scx_running
            }
        ),
        format!(
            "zram: {}",
            if snap.zram_active { "aktif" } else { "kapalı" }
        ),
    ];
    if !snap.amd_gpu_level.is_empty() {
        lines.push(format!("AMD GPU seviyesi: {}", snap.amd_gpu_level));
    }
    if !snap.x3d_mode.is_empty() {
        lines.push(format!("AMD 3D V-Cache: {}", snap.x3d_mode));
    }
    if !snap.kwin_allow_tearing.is_empty() {
        lines.push(format!("KWin AllowTearing: {}", snap.kwin_allow_tearing));
    }
    if !snap.kwin_latency_policy.is_empty() {
        lines.push(format!("KWin LatencyPolicy: {}", snap.kwin_latency_policy));
    }
    if !snap.notes.is_empty() {
        lines.push(format!("Not: {}", snap.notes));
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::{EnvGuard, TEST_ENV_LOCK};

    fn temp_state(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "abrek-snap-test-{}-{}-{}",
            label,
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn sample(name: &str) -> Snapshot {
        Snapshot {
            name: name.to_string(),
            created_at: 1_700_000_000.0,
            cpu_governor: "powersave".into(),
            epp: "balance_power".into(),
            power_profile: "balanced".into(),
            swappiness: 60,
            thp: "always".into(),
            vm_max_map_count: 65530,
            tcp_cc: "cubic".into(),
            tcp_qdisc: "fq_codel".into(),
            scx_running: "bpfland_1.1.4_x86_64".into(),
            scx_loader_enabled: Some(true),
            amd_gpu_level: "auto".into(),
            x3d_mode: "cache".into(),
            x3d_path: "/sys/bus/platform/drivers/amd_x3d_vcache/1/amd_x3d_mode".into(),
            kwin_allow_tearing: "true".into(),
            kwin_latency_policy: "Low".into(),
            abrek_sysctl_conf: "vm.swappiness = 60\n".into(),
            abrek_sysctl_bak: String::new(),
            config_captured: true,
            scx_loader_conf: Some("default_sched = \"scx_rusty\"\n# özel\n".into()),
            zram_generator_conf: Some("[zram0]\nzram-size = ram / 4\n".into()),
            pipewire_rt_conf: None,
            zram_active: true,
            kernel: "6.18.0".into(),
            notes: "test".into(),
        }
    }

    #[test]
    fn snapshot_save_load_list_delete_and_prune() {
        let _lock = TEST_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp_state("crud");
        let _guard = EnvGuard::set(&[("ABREK_STATE_DIR", dir.to_string_lossy().to_string())]);

        let s = sample("snap_1");
        save_snapshot(&s).unwrap();
        let loaded = load_snapshot("snap_1").unwrap();
        assert_eq!(loaded.cpu_governor, "powersave");
        assert_eq!(loaded.kwin_allow_tearing, "true");
        assert!(load("snap_1").is_some());
        assert!(load("yok").is_none());
        assert!(list_snapshots().iter().any(|x| x.name == "snap_1"));

        // Otomatik snapshot budama: en yeni 15 tutulur
        fs::create_dir_all(snapshots_dir()).unwrap();
        for i in 0..18 {
            let mut a = sample(&format!("auto_20260101_0000{:02}", i));
            fs::write(snapshot_path(&a.name), serde_json::to_string(&a).unwrap()).unwrap();
            // mtime sırası için created_at'i değiştirmek yeterli değil; isim sırası tie-break
            a.notes.clear();
        }
        let removed = prune_auto(15);
        assert_eq!(removed.len(), 3);
        assert_eq!(
            list_snapshots()
                .iter()
                .filter(|x| x.name.starts_with("auto_"))
                .count(),
            15
        );
        assert!(delete_snapshot("snap_1").is_ok());
        assert!(delete_snapshot("snap_1").is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn last_operation_requires_snapshot() {
        let _lock = TEST_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp_state("lastop");
        let _guard = EnvGuard::set(&[("ABREK_STATE_DIR", dir.to_string_lossy().to_string())]);
        assert!(get_last_operation().is_none());
        save_snapshot(&sample("op_snap")).unwrap();
        set_last_operation("op_snap", "test işlemi");
        let op = get_last_operation().unwrap();
        assert_eq!(op.snapshot, "op_snap");
        assert_eq!(op.description, "test işlemi");
        delete_snapshot("op_snap").unwrap();
        assert!(get_last_operation().is_none());
        clear_last_operation();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn diff_detects_changes_and_formats() {
        let before = sample("a");
        let mut after = sample("b");
        after.cpu_governor = "performance".into();
        after.swappiness = 180;
        after.scx_running = "scx_lavd".into();
        after.zram_active = true;
        after.kwin_allow_tearing = "false".into();
        let items = diff_snapshots(&before, &after);
        let keys: Vec<&str> = items.iter().map(|i| i.key.as_str()).collect();
        assert_eq!(
            keys,
            vec![
                "cpu_governor",
                "swappiness",
                "scx_running",
                "kwin_allow_tearing"
            ]
        );
        assert_eq!(items[0].before, "powersave");
        assert_eq!(items[0].after, "performance");
        assert_eq!(items[2].before, "bpfland");
        assert_eq!(items[2].after, "lavd");
        let text = format_diff(&items);
        assert!(text.contains("CPU governor: powersave → performance"));
        assert!(items.iter().all(|i| i.key != "zram_active"));
    }

    #[test]
    fn restore_commands_all_and_partial_categories() {
        let snap = sample("s");
        let cmds = restore_commands(&snap, None);
        // governor, epp, power_profile, swappiness, thp, max_map_count, tcp, amd_gpu, x3d,
        // scx (config_restore + scx_restart), kwin x2, sysctl_conf, zram, pipewire_rt
        assert_eq!(cmds.len(), 16);
        let ops: Vec<String> = cmds
            .iter()
            .filter_map(|c| c.ops.first())
            .filter_map(|o| o.get("op").and_then(|v| v.as_str()).map(|s| s.to_string()))
            .collect();
        assert!(ops.contains(&"governor".to_string()));
        assert!(ops.contains(&"scx_restart".to_string()));
        assert!(ops.contains(&"sysctl_restore_files".to_string()));
        let restores: Vec<&serde_json::Value> = cmds
            .iter()
            .filter_map(|c| c.ops.first())
            .filter(|o| o["op"] == "config_restore")
            .collect();
        assert_eq!(restores.len(), 3);
        let scx_r = restores.iter().find(|o| o["file"] == "scx_loader").unwrap();
        assert_eq!(scx_r["exists"], true);
        assert_eq!(scx_r["content"], "default_sched = \"scx_rusty\"\n# özel\n");
        let zram_r = restores
            .iter()
            .find(|o| o["file"] == "zram_generator")
            .unwrap();
        assert_eq!(zram_r["content"], "[zram0]\nzram-size = ram / 4\n");
        let pw_r = restores
            .iter()
            .find(|o| o["file"] == "pipewire_rt")
            .unwrap();
        assert_eq!(pw_r["exists"], false);
        assert!(pw_r["content"].is_null());
        assert!(cmds.iter().any(|c| c
            .argv
            .first()
            .map(|s| s == "powerprofilesctl")
            .unwrap_or(false)));
        assert!(cmds
            .iter()
            .any(|c| c.argv.iter().any(|a| a.contains("kwriteconfig"))));

        let partial = restore_commands(&snap, Some(&["governor", "sysctl_conf"]));
        assert_eq!(partial.len(), 2);
        let scx = restore_commands(&snap, Some(&["scx"]));
        assert_eq!(scx.len(), 2);
        assert_eq!(scx[0].ops[0]["op"], "config_restore");
        assert_eq!(scx[0].ops[0]["file"], "scx_loader");
        assert_eq!(scx[1].ops[0]["op"], "scx_restart");
        assert_eq!(scx[1].ops[0]["enabled"], true);

        // Servis önceden etkin değildiyse geri yükleme onu etkinleştirmemeli.
        let mut disabled = snap.clone();
        disabled.scx_loader_enabled = Some(false);
        let scx_disabled = restore_commands(&disabled, Some(&["scx"]));
        assert_eq!(scx_disabled.len(), 2);
        assert_eq!(scx_disabled[1].ops[0]["op"], "scx_restart");
        assert_eq!(scx_disabled[1].ops[0]["enabled"], false);

        let mut stopped = snap.clone();
        stopped.scx_running.clear();
        let scx2 = restore_commands(&stopped, Some(&["scx"]));
        assert_eq!(scx2.len(), 2);
        assert_eq!(scx2[0].ops[0]["op"], "config_restore");
        assert_eq!(scx2[1].ops[0]["op"], "scx_stop");
        assert_eq!(scx2[1].ops[0]["enabled"], true);

        // Alanı olmayan ara snapshot'larda enabled alanı gönderilmez (eski davranış).
        let mut unknown = snap.clone();
        unknown.scx_loader_enabled = None;
        let scx_unknown = restore_commands(&unknown, Some(&["scx"]));
        assert_eq!(scx_unknown[1].ops[0]["op"], "scx_restart");
        assert!(scx_unknown[1].ops[0].get("enabled").is_none());
        let stopped_unknown = restore_commands(
            &{
                let mut s = unknown.clone();
                s.scx_running.clear();
                s
            },
            Some(&["scx"]),
        );
        assert_eq!(stopped_unknown[1].ops[0]["op"], "scx_stop");
        assert!(stopped_unknown[1].ops[0].get("enabled").is_none());

        // Eski snapshot (config yakalanmamış) dosyaya dokunmadan eski davranışı korur.
        let mut legacy = snap.clone();
        legacy.config_captured = false;
        let legacy_scx = restore_commands(&legacy, Some(&["scx"]));
        assert_eq!(legacy_scx.len(), 1);
        assert_eq!(legacy_scx[0].ops[0]["op"], "scx_set");
        assert_eq!(legacy_scx[0].ops[0]["name"], "scx_bpfland");
        assert_eq!(legacy_scx[0].ops[0]["mode"], "gaming");
        assert!(restore_commands(&legacy, Some(&["zram", "pipewire_rt"])).is_empty());

        let steps = restore_steps(&snap, Some(&["governor", "thp", "sysctl_conf", "kwin"]));
        let labels: Vec<&str> = steps.iter().map(|(l, _)| l.as_str()).collect();
        assert_eq!(
            labels,
            vec![
                "CPU governor",
                "Transparent Hugepage",
                "KWin ayarları",
                "KWin ayarları",
                "Abrek sysctl dosyaları"
            ]
        );
        let chain = restore_command_chain(&snap);
        assert_eq!(chain[0], "bash");
        assert!(chain[2].contains("cpupower"));
    }

    #[test]
    fn sysctl_restore_op_nulls_when_absent() {
        let mut snap = sample("s");
        snap.abrek_sysctl_conf.clear();
        snap.abrek_sysctl_bak.clear();
        let cmds = restore_commands(&snap, Some(&["sysctl_conf"]));
        assert_eq!(cmds.len(), 1);
        let op = &cmds[0].ops[0];
        assert_eq!(op["op"], "sysctl_restore_files");
        assert!(op["conf"].is_null());
        assert!(op["bak"].is_null());
        let script = &cmds[0].argv[2];
        assert!(script.starts_with("sudo rm -f /etc/sysctl.d/99-abrekoptimizer.conf"));
        assert!(!script.contains("sysctl --system"));
    }

    #[test]
    fn capture_records_managed_configs_exactly_from_fixture_root() {
        let _lock = TEST_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp_state("fixture");
        let root = dir.join("etc-root");
        let etc = root.join("etc");
        fs::create_dir_all(&etc).unwrap();
        fs::create_dir_all(etc.join("security/limits.d")).unwrap();
        let scx_content = "# kullanıcının özel yapılandırması\ndefault_sched = \"scx_lavd\"\n\n[scheds.scx_lavd]\n";
        fs::write(etc.join("scx_loader.toml"), scx_content).unwrap();
        // zram-generator.conf yok; boş pipewire dosyası var (yokluktan ayrılmalı).
        fs::write(etc.join("security/limits.d/95-pipewire-rt.conf"), "").unwrap();
        let _guard = EnvGuard::set(&[
            (
                "ABREK_STATE_DIR",
                dir.join("state").to_string_lossy().to_string(),
            ),
            ("ABREK_ETC_ROOT", root.to_string_lossy().to_string()),
        ]);

        let snap = capture_with_notes("fixture_snap", "f").unwrap();
        assert!(snap.config_captured);
        assert_eq!(snap.scx_loader_conf.as_deref(), Some(scx_content));
        assert_eq!(snap.zram_generator_conf, None);
        assert_eq!(snap.pipewire_rt_conf.as_deref(), Some(""));

        // Diskteki dosya değişmiş olsa bile snapshot özgün içeriği birebir geri yazar.
        fs::write(etc.join("scx_loader.toml"), "bozulmuş\n").unwrap();
        let restored = load_snapshot("fixture_snap").unwrap();
        let cmds = restore_commands(&restored, Some(&["scx", "zram", "pipewire_rt"]));
        let ops: Vec<&serde_json::Value> = cmds.iter().filter_map(|c| c.ops.first()).collect();
        let scx_op = ops
            .iter()
            .find(|o| o["op"] == "config_restore" && o["file"] == "scx_loader")
            .unwrap();
        assert_eq!(scx_op["exists"], true);
        assert_eq!(scx_op["content"], scx_content);
        let zram_op = ops
            .iter()
            .find(|o| o["op"] == "config_restore" && o["file"] == "zram_generator")
            .unwrap();
        assert_eq!(zram_op["exists"], false);
        assert!(zram_op["content"].is_null());
        let pw_op = ops
            .iter()
            .find(|o| o["op"] == "config_restore" && o["file"] == "pipewire_rt")
            .unwrap();
        assert_eq!(pw_op["exists"], true);
        assert_eq!(pw_op["content"], "");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn snapshot_from_status_and_diff_from_status() {
        let st = Status {
            cpu_governor: "performance".into(),
            swappiness: 10,
            thp: "madvise".into(),
            tcp_cc: "bbr".into(),
            tcp_qdisc: "fq".into(),
            zram_active: false,
            ..Default::default()
        };
        let before = snapshot_from_status(&st, "before");
        let base = Status {
            cpu_governor: "powersave".into(),
            swappiness: 60,
            thp: "always".into(),
            zram_active: true,
            ..Default::default()
        };
        let snap = snapshot_from_status(&base, "s");
        let items = diff_from_status(&snap, &st);
        let keys: Vec<&str> = items.iter().map(|i| i.key.as_str()).collect();
        assert_eq!(
            keys,
            vec![
                "cpu_governor",
                "swappiness",
                "thp",
                "tcp_cc",
                "tcp_qdisc",
                "zram_active"
            ]
        );
        assert_eq!(before.thp, "madvise");
    }

    #[test]
    fn old_snapshot_format_is_backward_compatible() {
        let old = r#"{
            "name": "old_snap", "created_at": 1700000000.0, "governor": "performance",
            "epp": "", "power_profile": "", "swappiness": 10, "thp": "madvise",
            "tcp_cc": "bbr", "tcp_qdisc": "fq", "vm_max_map_count": 1048576,
            "amd_gpu_level": "", "x3d_mode": "", "scx_running": "", "kwin_allow_tearing": true,
            "kwin_latency_policy": "ExtremelyLow"
        }"#;
        let s: Snapshot = serde_json::from_str(old).unwrap();
        assert_eq!(s.cpu_governor, "performance");
        assert_eq!(s.kwin_allow_tearing, "true");
        assert!(s.abrek_sysctl_conf.is_empty());
        assert_eq!(s.scx_loader_enabled, None);
        assert!(!s.config_captured);
    }

    #[test]
    fn format_snapshot_contains_fields() {
        let text = format_snapshot(&sample("s"));
        assert!(text.contains("Snapshot: s"));
        assert!(text.contains("Governor: powersave"));
        assert!(text.contains("vm.max_map_count: 65530"));
        assert!(text.contains("AMD 3D V-Cache: cache"));
        assert!(text.contains("Not: test"));
    }
}
