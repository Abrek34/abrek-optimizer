//! 2. aşama — Oturum kaydı, geri alma ve gözetmen.
//!
//! Geçici runtime değişiklikleri (ör. IRQ CPU listesi) uygulanmadan önce eski
//! değerleriyle birlikte durum dizinine yazılır:
//! `$ABREK_STATE_DIR/oyunmodu/sessions/<oturum>.json`.
//!
//! - Normal çıkışta veya sinyalde değişiklikler otomatik geri alınır.
//! - Süreç çökerse/öldürülürse oturum `active` kalır; `oyunmodu oturum` bunu
//!   `stale` olarak gösterir ve `oyunmodu geri-al` eski değerleri root
//!   yardımcısı üzerinden geri yazar.
//! - Kalıcı hiçbir dosya/servis ayarı yazılmaz; yalnızca bu durum arşivi tutulur.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::path::PathBuf;

use crate::core::paths;
use crate::oyunmodu::topology;
use crate::oyunmodu::OyunError;

pub const SCHEMA_VERSION: u32 = 1;

fn err<T>(msg: impl Into<String>) -> Result<T, OyunError> {
    Err(OyunError(msg.into()))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionStatus {
    Active,
    Restored,
    Failed,
}

impl SessionStatus {
    pub fn label_tr(self) -> &'static str {
        match self {
            SessionStatus::Active => "etkin",
            SessionStatus::Restored => "geri alındı",
            SessionStatus::Failed => "başarısız",
        }
    }
}

/// Oturumda kaydedilen tek bir geçici değişiklik.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SessionChange {
    IrqAffinity {
        irq: u32,
        labels: String,
        old_cpus: String,
        new_cpus: String,
    },
}

impl SessionChange {
    pub fn validate(&self) -> Result<(), String> {
        match self {
            SessionChange::IrqAffinity {
                irq,
                old_cpus,
                new_cpus,
                ..
            } => {
                if *irq == 0 || *irq > 65_535 {
                    return Err(format!("Geçersiz IRQ numarası: {irq}"));
                }
                topology::parse_cpu_list_strict(old_cpus)
                    .map_err(|e| format!("Eski IRQ CPU listesi geçersiz: {e}"))?;
                topology::parse_cpu_list_strict(new_cpus)
                    .map_err(|e| format!("Yeni IRQ CPU listesi geçersiz: {e}"))?;
            }
        }
        Ok(())
    }

    /// Değişikliği eski değerine döndürecek privhelper işlemi.
    pub fn restore_op(&self) -> Value {
        match self {
            SessionChange::IrqAffinity { irq, old_cpus, .. } => serde_json::json!({
                "op": "irq_affinity",
                "irq": irq,
                "cpus": old_cpus,
            }),
        }
    }

    pub fn target(&self) -> String {
        match self {
            SessionChange::IrqAffinity { irq, .. } => format!("IRQ {irq}"),
        }
    }

    pub fn summary_tr(&self) -> String {
        match self {
            SessionChange::IrqAffinity {
                irq,
                labels,
                old_cpus,
                new_cpus,
            } => format!("IRQ {irq} ({labels}): CPU {old_cpus} → {new_cpus}"),
        }
    }

    pub fn restore_summary_tr(&self) -> String {
        match self {
            SessionChange::IrqAffinity {
                irq,
                labels,
                old_cpus,
                new_cpus,
            } => format!("IRQ {irq} ({labels}): CPU {new_cpus} → {old_cpus} (eski değer)"),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Session {
    pub schema_version: u32,
    pub session_id: String,
    pub created_at: String,
    pub updated_at: String,
    pub closed_at: Option<String>,
    /// Bu oturumu oluşturan süreç (çalışan oyun sarmalayıcısı); elle yönetilen
    /// oturumlarda `None`.
    pub pid: Option<u32>,
    pub command: Option<Vec<String>>,
    pub status: SessionStatus,
    pub changes: Vec<SessionChange>,
    pub notes: Vec<String>,
}

/// Listeleme/JSON çıktısı için etkin durumu (stale dahil) hesaplanmış görünüm.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionView {
    #[serde(flatten)]
    pub session: Session,
    /// active | stale | restored | failed
    pub effective_state: String,
    pub pid_alive: Option<bool>,
}

pub fn sessions_root() -> PathBuf {
    paths::state_dir().join("oyunmodu").join("sessions")
}

fn slug_ok(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 96
        && id != "."
        && id != ".."
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

pub fn session_path(id: &str) -> Result<PathBuf, OyunError> {
    if !slug_ok(id) {
        return err(format!("Geçersiz oturum adı: '{id}'."));
    }
    Ok(sessions_root().join(format!("{id}.json")))
}

fn now_rfc3339() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

fn write_atomic(path: &PathBuf, session: &Session) -> Result<(), OyunError> {
    let parent = path
        .parent()
        .ok_or_else(|| OyunError("Oturum yolu geçersiz.".into()))?;
    fs::create_dir_all(parent)
        .map_err(|e| OyunError(format!("Oturum dizini oluşturulamadı: {e}")))?;
    let json = serde_json::to_string_pretty(session)
        .map_err(|e| OyunError(format!("Oturum serileştirilemedi: {e}")))?;
    let tmp = parent.join(format!(
        ".{}.tmp-{}",
        session.session_id,
        std::process::id()
    ));
    if let Err(e) = fs::write(&tmp, format!("{json}\n")) {
        let _ = fs::remove_file(&tmp);
        return err(format!("Oturum dosyası yazılamadı: {e}"));
    }
    if let Err(e) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return err(format!("Oturum dosyası kaydedilemedi: {e}"));
    }
    Ok(())
}

/// PID hâlâ yaşıyor mu? (EPERM = başka kullanıcıya ait ama yaşıyor.)
pub fn is_pid_alive(pid: u32) -> bool {
    if pid == 0 || pid > i32::MAX as u32 {
        return false;
    }
    let rc = unsafe { libc::kill(pid as i32, 0) };
    if rc == 0 {
        return true;
    }
    std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

fn next_session_id(pid: Option<u32>) -> String {
    let stamp = chrono::Utc::now().format("%Y%m%d-%H%M%S").to_string();
    let base = match pid {
        Some(p) => format!("{stamp}-{p}"),
        None => stamp,
    };
    for n in 1..=999u32 {
        let id = if n == 1 {
            base.clone()
        } else {
            format!("{base}-{n}")
        };
        if let Ok(path) = session_path(&id) {
            if !path.exists() {
                return id;
            }
        }
    }
    format!("{base}-{}", std::process::id())
}

/// Yeni bir oturum oluşturur; çağıran değişiklikleri uygulamadan ÖNCE çağırmalıdır.
pub fn create_session(
    pid: Option<u32>,
    command: Option<Vec<String>>,
    changes: Vec<SessionChange>,
    notes: Vec<String>,
) -> Result<Session, OyunError> {
    for (i, c) in changes.iter().enumerate() {
        c.validate()
            .map_err(|e| OyunError(format!("Oturum değişikliği #{i} geçersiz: {e}")))?;
        if changes[..i].iter().any(|prev| prev.target() == c.target()) {
            return err(format!(
                "Aynı hedef ({}) oturumda iki kez değiştirilemez.",
                c.target()
            ));
        }
    }
    let id = next_session_id(pid);
    let path = session_path(&id)?;
    let now = now_rfc3339();
    let session = Session {
        schema_version: SCHEMA_VERSION,
        session_id: id,
        created_at: now.clone(),
        updated_at: now,
        closed_at: None,
        pid,
        command,
        status: SessionStatus::Active,
        changes,
        notes,
    };
    write_atomic(&path, &session)?;
    Ok(session)
}

fn validate_loaded(meta: &Session, expected_id: &str) -> Result<(), OyunError> {
    if meta.schema_version > SCHEMA_VERSION {
        return err(format!(
            "Oturum şeması bu sürümden yeni (v{} > v{}).",
            meta.schema_version, SCHEMA_VERSION
        ));
    }
    if meta.session_id != expected_id {
        return err(format!(
            "Oturum meta verisindeki ad ('{}') dosya adıyla ('{}') uyuşmuyor.",
            meta.session_id, expected_id
        ));
    }
    for (i, c) in meta.changes.iter().enumerate() {
        c.validate()
            .map_err(|e| OyunError(format!("Oturum değişikliği #{i} bozuk: {e}")))?;
    }
    Ok(())
}

pub fn load_session(id: &str) -> Result<Session, OyunError> {
    let path = session_path(id)?;
    let text = fs::read_to_string(&path)
        .map_err(|e| OyunError(format!("Oturum bulunamadı veya okunamadı ({id}): {e}")))?;
    let meta: Session = serde_json::from_str(&text)
        .map_err(|e| OyunError(format!("Oturum meta verisi bozuk ({id}): {e}")))?;
    validate_loaded(&meta, id)?;
    Ok(meta)
}

pub fn save_session(session: &Session) -> Result<(), OyunError> {
    validate_loaded(session, &session.session_id)?;
    let path = session_path(&session.session_id)?;
    write_atomic(&path, session)
}

/// Kayıtlı tüm oturumları en yeniden eskiye sıralar.
pub fn list_sessions() -> Result<Vec<Session>, OyunError> {
    let root = sessions_root();
    let rd = match fs::read_dir(&root) {
        Ok(rd) => rd,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return err(format!("Oturumlar dizini okunamadı: {e}")),
    };
    let mut out = Vec::new();
    for entry in rd.flatten() {
        let path = entry.path();
        if !path.is_file() || path.extension().and_then(|s| s.to_str()) != Some("json") {
            continue;
        }
        let Some(id) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        if let Ok(s) = load_session(id) {
            out.push(s);
        }
    }
    out.sort_by(|a, b| {
        b.created_at
            .cmp(&a.created_at)
            .then_with(|| b.session_id.cmp(&a.session_id))
    });
    Ok(out)
}

pub fn effective_state(session: &Session) -> &'static str {
    match session.status {
        SessionStatus::Active => {
            if let Some(pid) = session.pid {
                if !is_pid_alive(pid) {
                    return "stale";
                }
            }
            "active"
        }
        SessionStatus::Restored => "restored",
        SessionStatus::Failed => "failed",
    }
}

pub fn effective_state_tr(session: &Session) -> &'static str {
    match effective_state(session) {
        "active" => "etkin",
        "stale" => "sahipsiz/çökük (geri alma bekliyor)",
        "restored" => "geri alındı",
        "failed" => "başarısız (geri alındı)",
        _ => "bilinmiyor",
    }
}

pub fn view(session: &Session) -> SessionView {
    let pid_alive = session.pid.map(is_pid_alive);
    SessionView {
        session: session.clone(),
        effective_state: effective_state(session).to_string(),
        pid_alive,
    }
}

fn touch(session: &mut Session, note: Option<&str>) {
    session.updated_at = now_rfc3339();
    if let Some(n) = note {
        if !n.is_empty() {
            session.notes.push(n.to_string());
        }
    }
}

fn close(
    session: &mut Session,
    status: SessionStatus,
    note: Option<&str>,
) -> Result<(), OyunError> {
    session.status = status;
    session.closed_at = Some(now_rfc3339());
    touch(session, note);
    save_session(session)
}

/// Uygulama tamamen başarısız oldu ve geri alma da başarılıysa oturumu kapatır.
pub fn mark_failed(id: &str, note: &str) -> Result<Session, OyunError> {
    let mut s = load_session(id)?;
    close(&mut s, SessionStatus::Failed, Some(note))?;
    Ok(s)
}

/// Uygulama kısmen başarısız ve geri alma da başarısız olduysa oturumu etkin
/// bırakıp not ekler (kullanıcı `geri-al` ile tekrar denemelidir).
pub fn append_note(id: &str, note: &str) -> Result<Session, OyunError> {
    let mut s = load_session(id)?;
    touch(&mut s, Some(note));
    save_session(&s)?;
    Ok(s)
}

/// Etkin oturumun değişikliklerini eski değerlerine döndürecek privhelper işlemleri.
pub fn pending_restore_ops(session: &Session) -> Vec<Value> {
    session.changes.iter().map(|c| c.restore_op()).collect()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RestoreResult {
    pub session_id: String,
    pub restored_changes: usize,
    pub operations: usize,
    pub status: SessionStatus,
}

/// Bir oturumu verilen işlem yürütücüsüyle geri alır.
///
/// Yürütücü hata dönerse oturum etkin kalır ve not eklenir; kullanıcı tekrar
/// deneyebilir. Başarıda oturum `restored` olarak kapatılır.
pub fn restore_session_with<F>(id: &str, runner: F) -> Result<RestoreResult, OyunError>
where
    F: FnOnce(&[Value]) -> Result<(), String>,
{
    let mut session = load_session(id)?;
    match session.status {
        SessionStatus::Active => {}
        SessionStatus::Restored => {
            return err(format!("Oturum zaten geri alınmış: {id}"));
        }
        SessionStatus::Failed => {
            return err(format!(
                "Oturum başarısız olarak kapatılmış; geri alınacak değişiklik yok: {id}"
            ));
        }
    }
    let ops = pending_restore_ops(&session);
    if !ops.is_empty() {
        if let Err(e) = runner(&ops) {
            touch(&mut session, Some(&format!("geri alma başarısız: {e}")));
            save_session(&session)?;
            return err(format!(
                "Oturum {id} geri alınamadı: {e}. Oturum etkin bırakıldı; sorunu giderip tekrar deneyin."
            ));
        }
    }
    let restored_changes = session.changes.len();
    let operations = ops.len();
    close(
        &mut session,
        SessionStatus::Restored,
        Some("geri alma tamamlandı"),
    )?;
    Ok(RestoreResult {
        session_id: id.to_string(),
        restored_changes,
        operations,
        status: SessionStatus::Restored,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::{EnvGuard, TEST_ENV_LOCK};
    use std::sync::atomic::{AtomicU32, Ordering};

    static COUNTER: AtomicU32 = AtomicU32::new(0);

    fn temp_dir(label: &str) -> PathBuf {
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "abrek-oyunmodu-session-{}-{}-{}",
            std::process::id(),
            label,
            id
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn irq_change(irq: u32, old: &str, new: &str) -> SessionChange {
        SessionChange::IrqAffinity {
            irq,
            labels: "vmwgfx".into(),
            old_cpus: old.into(),
            new_cpus: new.into(),
        }
    }

    #[test]
    fn create_list_restore_roundtrip() {
        let _lock = TEST_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let tmp = temp_dir("roundtrip");
        let _guard = EnvGuard::set(&[("ABREK_STATE_DIR", tmp.to_string_lossy().to_string())]);
        let s = create_session(
            None,
            None,
            vec![irq_change(16, "0-11", "0-3")],
            vec!["elle test".into()],
        )
        .unwrap();
        assert_eq!(s.status, SessionStatus::Active);
        assert_eq!(effective_state(&s), "active");
        let listed = list_sessions().unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].session_id, s.session_id);

        let ops = pending_restore_ops(&s);
        assert_eq!(ops.len(), 1);
        assert_eq!(ops[0]["op"], "irq_affinity");
        assert_eq!(ops[0]["irq"], 16);
        assert_eq!(ops[0]["cpus"], "0-11");

        let mut seen: Vec<Value> = Vec::new();
        let res = restore_session_with(&s.session_id, |ops| {
            seen = ops.to_vec();
            Ok(())
        })
        .unwrap();
        assert_eq!(res.status, SessionStatus::Restored);
        assert_eq!(seen, ops);
        let loaded = load_session(&s.session_id).unwrap();
        assert_eq!(loaded.status, SessionStatus::Restored);
        assert!(loaded.closed_at.is_some());
        assert_eq!(effective_state(&loaded), "restored");

        // İkinci geri alma hata verir.
        assert!(restore_session_with(&s.session_id, |_| Ok(())).is_err());

        // Aynı saniyede ikinci oturum farklı kimlik alır.
        let s2 = create_session(None, None, vec![], vec![]).unwrap();
        assert_ne!(s2.session_id, s.session_id);
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn failed_restore_keeps_session_active_and_retry_works() {
        let _lock = TEST_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let tmp = temp_dir("retry");
        let _guard = EnvGuard::set(&[("ABREK_STATE_DIR", tmp.to_string_lossy().to_string())]);
        let s = create_session(None, None, vec![irq_change(16, "0-11", "0-3")], vec![]).unwrap();
        let e =
            restore_session_with(&s.session_id, |_| Err("pkexec reddedildi".into())).unwrap_err();
        assert!(e.0.contains("geri alınamadı"), "{e}");
        let loaded = load_session(&s.session_id).unwrap();
        assert_eq!(loaded.status, SessionStatus::Active);
        assert!(loaded
            .notes
            .iter()
            .any(|n| n.contains("geri alma başarısız")));

        // Tekrar deneme başarılı olur.
        restore_session_with(&s.session_id, |_| Ok(())).unwrap();
        assert_eq!(
            load_session(&s.session_id).unwrap().status,
            SessionStatus::Restored
        );
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn stale_detection_and_failed_apply_marking() {
        let _lock = TEST_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let tmp = temp_dir("stale");
        let _guard = EnvGuard::set(&[("ABREK_STATE_DIR", tmp.to_string_lossy().to_string())]);
        let live = create_session(Some(std::process::id()), None, vec![], vec![]).unwrap();
        assert_eq!(effective_state(&live), "active");
        let dead = create_session(
            Some(u32::MAX),
            None,
            vec![irq_change(16, "0-11", "0-3")],
            vec![],
        )
        .unwrap();
        assert_eq!(effective_state(&dead), "stale");
        assert_eq!(view(&dead).effective_state, "stale");
        assert_eq!(view(&dead).pid_alive, Some(false));

        let failed = mark_failed(&dead.session_id, "uygulama hatası; geri alındı").unwrap();
        assert_eq!(failed.status, SessionStatus::Failed);
        assert_eq!(effective_state_tr(&failed), "başarısız (geri alındı)");
        assert!(restore_session_with(&dead.session_id, |_| Ok(())).is_err());

        append_note(&live.session_id, "not").unwrap();
        assert!(load_session(&live.session_id)
            .unwrap()
            .notes
            .contains(&"not".to_string()));

        // Geçersiz kimlik / yol geçişi reddedilir.
        assert!(load_session("../x").is_err());
        assert!(session_path("../../etc/passwd").is_err());
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn invalid_changes_are_rejected() {
        let _lock = TEST_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let tmp = temp_dir("invalid");
        let _guard = EnvGuard::set(&[("ABREK_STATE_DIR", tmp.to_string_lossy().to_string())]);
        assert!(create_session(None, None, vec![irq_change(0, "0-1", "0")], vec![]).is_err());
        assert!(create_session(None, None, vec![irq_change(16, "bozuk", "0")], vec![]).is_err());
        assert!(create_session(None, None, vec![irq_change(16, "0-1", "3-1")], vec![]).is_err());
        // Aynı IRQ iki kez eklenemez.
        assert!(create_session(
            None,
            None,
            vec![irq_change(16, "0-1", "0"), irq_change(16, "0", "1")],
            vec![]
        )
        .is_err());
        let _ = fs::remove_dir_all(&tmp);
    }
}
