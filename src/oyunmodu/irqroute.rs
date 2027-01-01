//! 6. aşama — IRQ CPU yönlendirme planı ve geçici uygulaması.
//!
//! - Plan tamamen salt okunurdur: `/proc/interrupts`, `/proc/irq/*/smp_affinity_list`
//!   ve `/sys` okunur.
//! - Uygulama yalnızca kullanıcı açıkça `--uygula` dediğinde ve privhelper'ın
//!   `irq_affinity` işlemiyle yapılır; kalıcı hiçbir ayar yazılmaz.
//! - Uygulamadan önce eski CPU listeleri oturum dosyasına kaydedilir; hata halinde
//!   otomatik geri alınır, süreç çökerse `oyunmodu geri-al` geri yazar.
//! - Paylaşımlı IRQ hatları varsayılan olarak atlanır; diğer aygıtları etkilemeyi
//!   kabul etmek için `--paylasimli` gerekir.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;

use crate::oyunmodu::discover::SystemRoots;
use crate::oyunmodu::irq::{self, IrqKind};
use crate::oyunmodu::session::{self, Session, SessionChange};
use crate::oyunmodu::topology::{self, format_cpu_list};
use crate::oyunmodu::OyunError;

fn err<T>(msg: impl Into<String>) -> Result<T, OyunError> {
    Err(OyunError(msg.into()))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IrqSelection {
    /// Tüm GPU IRQ hatları.
    Gpu,
    /// Kullanıcının açıkça verdiği IRQ numaraları.
    Irqs(Vec<u32>),
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct IrqLinePlan {
    pub irq: u32,
    pub labels: String,
    pub kinds: Vec<IrqKind>,
    pub shared: bool,
    pub old_cpus: String,
    pub new_cpus: String,
    pub selected: bool,
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct IrqPlan {
    pub target_cpus: Vec<u32>,
    pub target_list: String,
    pub lines: Vec<IrqLinePlan>,
    pub selected: usize,
    pub warnings: Vec<String>,
}

impl IrqPlan {
    pub fn selected_lines(&self) -> impl Iterator<Item = &IrqLinePlan> {
        self.lines.iter().filter(|l| l.selected)
    }

    pub fn changes(&self) -> Vec<SessionChange> {
        self.selected_lines()
            .map(|l| SessionChange::IrqAffinity {
                irq: l.irq,
                labels: l.labels.clone(),
                old_cpus: l.old_cpus.clone(),
                new_cpus: l.new_cpus.clone(),
            })
            .collect()
    }

    pub fn apply_ops(&self) -> Vec<Value> {
        self.selected_lines()
            .map(|l| irq_affinity_op(l.irq, &l.new_cpus))
            .collect()
    }

    pub fn format_text(&self) -> String {
        let mut out = String::new();
        out.push_str("IRQ CPU Yönlendirme Planı (salt okunur)\n");
        out.push_str(&format!(
            "Hedef CPU'lar: {} ({})\n",
            self.target_list,
            format_cpu_list(&self.target_cpus)
        ));
        if self.lines.is_empty() {
            out.push_str("  (değerlendirilecek IRQ hattı bulunamadı)\n");
        } else {
            out.push_str("Satırlar:\n");
            for l in &self.lines {
                let kinds = if l.kinds.is_empty() {
                    "?".to_string()
                } else {
                    l.kinds
                        .iter()
                        .map(|k| k.label())
                        .collect::<Vec<_>>()
                        .join("+")
                };
                let mark = if l.selected { "SEÇİLDİ" } else { "atlandı" };
                out.push_str(&format!(
                    "  IRQ {:<5} {:<14} {:<11} CPU {} → {}  {}",
                    l.irq, l.labels, kinds, l.old_cpus, l.new_cpus, mark
                ));
                if let Some(r) = &l.reason {
                    out.push_str(&format!(" ({r})"));
                }
                out.push('\n');
            }
        }
        if !self.warnings.is_empty() {
            out.push_str("Uyarılar:\n");
            for w in &self.warnings {
                out.push_str(&format!("  - {w}\n"));
            }
        }
        out.push_str(&format!(
            "Seçili hat: {}/{} | Root işlemi (yalnızca --uygula ile): privhelper irq_affinity → /proc/irq/<N>/smp_affinity_list = {}\n",
            self.selected,
            self.lines.len(),
            self.target_list
        ));
        out.push_str("Geri alma: eski CPU listeleri oturum kaydına yazılır; `oyunmodu geri-al --oturum <ID> --uygula` ile geri yazılır.\n");
        out
    }
}

pub fn irq_affinity_op(irq: u32, cpus: &str) -> Value {
    serde_json::json!({
        "op": "irq_affinity",
        "irq": irq,
        "cpus": cpus.trim(),
    })
}

fn proc_irq_affinity_path(roots: &SystemRoots, irq: u32) -> std::path::PathBuf {
    roots
        .proc_root
        .join("irq")
        .join(irq.to_string())
        .join("smp_affinity_list")
}

fn read_old_affinity(roots: &SystemRoots, irq: u32) -> Result<String, String> {
    let path = proc_irq_affinity_path(roots, irq);
    let raw = fs::read_to_string(&path).map_err(|e| {
        format!(
            "IRQ {irq}: smp_affinity_list okunamadı ({}): {e}",
            path.display()
        )
    })?;
    // Çekirdek dosya içeriğini satır sonuyla döndürür; kullanıcı girdisi için
    // katı ayrıştırıcı boşluk kabul etmediğinden yalnızca dosya uçlarını kırp.
    let cpus = topology::parse_cpu_list_strict(raw.trim())
        .map_err(|e| format!("IRQ {irq}: mevcut CPU listesi geçersiz: {e}"))?;
    Ok(format_cpu_list(&cpus))
}

fn make_line(
    irq: u32,
    labels: String,
    kinds: Vec<IrqKind>,
    target_list: &str,
    old_cpus: String,
    allow_shared: bool,
    warnings: &mut Vec<String>,
) -> IrqLinePlan {
    let shared = kinds.len() > 1
        || labels.contains(',')
        || labels.to_ascii_lowercase().contains(" snd_")
        || labels.to_ascii_lowercase().contains(" xhci");
    let (selected, reason) = if old_cpus == target_list {
        (false, Some("zaten hedef CPU listesinde".to_string()))
    } else if shared && !allow_shared {
        (
            false,
            Some("paylaşımlı hat; --paylasimli ile dahil edilebilir".to_string()),
        )
    } else {
        (true, None)
    };
    if selected && shared {
        warnings.push(format!(
            "IRQ {irq} paylaşımlı ({labels}); hedef değişikliği diğer aygıtların kesmelerini de etkiler."
        ));
    }
    IrqLinePlan {
        irq,
        labels,
        kinds,
        shared,
        old_cpus,
        new_cpus: target_list.to_string(),
        selected,
        reason,
    }
}

/// Salt okunur IRQ yönlendirme planını üretir.
pub fn plan_irq_move_with(
    roots: &SystemRoots,
    target_cpus: &[u32],
    selection: &IrqSelection,
    allow_shared: bool,
) -> Result<IrqPlan, OyunError> {
    let topo = topology::from_sysfs(&roots.sys);
    let target =
        topology::normalize_online_cpus(target_cpus, &topo.online_cpus).map_err(OyunError)?;
    let target_list = format_cpu_list(&target);

    let pci = irq::scan_pci(&roots.sys);
    let interrupts = fs::read_to_string(roots.proc_root.join("interrupts")).unwrap_or_default();
    let parsed = irq::parse_proc_interrupts(&interrupts, &pci);
    let mut lines = Vec::new();
    let mut warnings = Vec::new();

    match selection {
        IrqSelection::Gpu => {
            for line in parsed.iter().filter(|l| l.kinds.contains(&IrqKind::Gpu)) {
                let Some(num) = line.irq else {
                    continue;
                };
                let old_cpus = match read_old_affinity(roots, num) {
                    Ok(v) => v,
                    Err(e) => {
                        lines.push(IrqLinePlan {
                            irq: num,
                            labels: line.labels.clone(),
                            kinds: line.kinds.clone(),
                            shared: line.kinds.len() > 1 || line.labels.contains(','),
                            old_cpus: "?".into(),
                            new_cpus: target_list.clone(),
                            selected: false,
                            reason: Some(format!("mevcut affinity okunamadı: {e}")),
                        });
                        continue;
                    }
                };
                lines.push(make_line(
                    num,
                    line.labels.clone(),
                    line.kinds.clone(),
                    &target_list,
                    old_cpus,
                    allow_shared,
                    &mut warnings,
                ));
            }
            if lines.is_empty() {
                warnings.push(
                    "GPU IRQ satırı bulunamadı (/proc/interrupts + PCI taraması); taşıma planı boş."
                        .to_string(),
                );
            }
        }
        IrqSelection::Irqs(requested) => {
            let mut nums = requested.clone();
            nums.sort_unstable();
            nums.dedup();
            if nums.is_empty() {
                return err("En az bir IRQ numarası gerekli (--hat).");
            }
            for num in nums {
                if num == 0 || num > 65_535 {
                    return err(format!("Geçersiz IRQ numarası: {num}"));
                }
                let known = parsed.iter().find(|l| l.irq == Some(num));
                let labels = known
                    .map(|l| l.labels.clone())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| "bilinmeyen aygıt".to_string());
                let kinds = known.map(|l| l.kinds.clone()).unwrap_or_default();
                // Açıkça istenen hatta affinity okunamıyorsa sessizce geçme.
                let old_cpus = read_old_affinity(roots, num).map_err(OyunError)?;
                lines.push(make_line(
                    num,
                    labels,
                    kinds,
                    &target_list,
                    old_cpus,
                    allow_shared,
                    &mut warnings,
                ));
            }
        }
    }

    let skipped_shared = lines
        .iter()
        .filter(|l| {
            !l.selected
                && l.reason
                    .as_deref()
                    .is_some_and(|r| r.contains("paylaşımlı"))
        })
        .count();
    if skipped_shared > 0 {
        warnings.push(format!(
            "{skipped_shared} paylaşımlı IRQ hattı atlandı; dahil etmek için --paylasimli kullanın."
        ));
    }
    if !topo.online_cpus.is_empty() && target.len() == topo.online_cpus.len() {
        warnings.push(
            "Hedef CPU listesi tüm çevrimiçi CPU'ları kapsıyor; ayrı ev sahibi CPU yok."
                .to_string(),
        );
    }
    let selected = lines.iter().filter(|l| l.selected).count();
    if selected == 0 && !lines.is_empty() {
        warnings.push("Seçili IRQ hattı yok; uygulanacak değişiklik bulunmuyor.".to_string());
    }

    Ok(IrqPlan {
        target_cpus: target,
        target_list,
        lines,
        selected,
        warnings,
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApplyOutcome {
    pub session: Session,
    pub applied_lines: usize,
}

/// Planı geçici olarak uygular: önce oturum kaydı oluşturulur, sonra root
/// işlemi çağrılır. Uygulama hata verirse tüm eski değerler otomatik geri yazılır.
pub fn apply_plan_with<F>(
    plan: &IrqPlan,
    pid: Option<u32>,
    command: Option<Vec<String>>,
    runner: F,
) -> Result<ApplyOutcome, OyunError>
where
    F: Fn(&[Value]) -> Result<(), String>,
{
    if plan.selected == 0 {
        return err("Seçili IRQ hattı yok; uygulanacak değişiklik bulunmuyor.");
    }
    let changes = plan.changes();
    let ops = plan.apply_ops();
    let session = session::create_session(
        pid,
        command,
        changes,
        vec![format!(
            "IRQ CPU listesi geçici olarak {} hedefine taşınıyor",
            plan.target_list
        )],
    )?;
    if let Err(e) = runner(&ops) {
        let rollback_ops = session::pending_restore_ops(&session);
        match runner(&rollback_ops) {
            Ok(()) => {
                session::mark_failed(
                    &session.session_id,
                    &format!("IRQ uygulama hatası; tüm değişiklikler geri alındı: {e}"),
                )?;
                err(format!(
                    "IRQ taşıma uygulanamadı: {e}. Değişiklikler geri alındı."
                ))
            }
            Err(re) => {
                session::append_note(
                    &session.session_id,
                    &format!("IRQ uygulama hatası: {e}; otomatik geri alma başarısız: {re}"),
                )?;
                err(format!(
                    "IRQ taşıma kısmen uygulanmış olabilir: {e}. Otomatik geri alma başarısız: {re}. \
                     Elle geri almak için: oyunmodu geri-al --oturum {} --uygula",
                    session.session_id
                ))
            }
        }
    } else {
        Ok(ApplyOutcome {
            session,
            applied_lines: plan.selected,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::{EnvGuard, TEST_ENV_LOCK};
    use crate::oyunmodu::session::{self, SessionStatus};
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU32, Ordering};

    static COUNTER: AtomicU32 = AtomicU32::new(0);

    fn temp_dir(label: &str) -> PathBuf {
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "abrek-oyunmodu-irqroute-{}-{}-{}",
            std::process::id(),
            label,
            id
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write(path: &Path, text: &str) {
        if let Some(p) = path.parent() {
            fs::create_dir_all(p).unwrap();
        }
        fs::write(path, text).unwrap();
    }

    fn fixture_roots(dir: &Path, online: &[u32]) -> SystemRoots {
        let sys = dir.join("sys");
        let proc_root = dir.join("proc");
        for cpu in online {
            fs::create_dir_all(sys.join(format!("devices/system/cpu/cpu{cpu}"))).unwrap();
        }
        let mut interrupts = String::from("           CPU0       CPU1\n");
        for (i, cpu) in online.iter().enumerate() {
            let _ = (i, cpu);
        }
        interrupts.push_str(" 16:         10          0   PCI-MSI 1-edge      vmwgfx\n");
        interrupts
            .push_str(" 18:          5          0   PCI-MSI 2-edge      vmwgfx,snd_ens1371\n");
        write(&proc_root.join("interrupts"), &interrupts);
        write(&proc_root.join("irq/16/smp_affinity_list"), "0-7\n");
        write(&proc_root.join("irq/18/smp_affinity_list"), "0-7\n");
        SystemRoots {
            sys,
            proc_root,
            etc: dir.join("etc"),
            host_probes: false,
        }
    }

    #[test]
    fn gpu_plan_selects_exclusive_line_and_skips_shared_by_default() {
        let tmp = temp_dir("plan");
        let roots = fixture_roots(&tmp, &[0, 1, 2, 3, 4, 5, 6, 7]);
        let plan = plan_irq_move_with(&roots, &[0, 1, 2, 3], &IrqSelection::Gpu, false).unwrap();
        assert_eq!(plan.target_list, "0-3");
        assert_eq!(plan.selected, 1, "{:?}", plan.lines);
        let l16 = plan.lines.iter().find(|l| l.irq == 16).unwrap();
        assert!(l16.selected);
        assert!(!l16.shared);
        assert_eq!(l16.old_cpus, "0-7");
        let l18 = plan.lines.iter().find(|l| l.irq == 18).unwrap();
        assert!(!l18.selected);
        assert!(l18.shared);
        assert!(l18.reason.as_deref().unwrap().contains("paylaşımlı"));
        assert!(plan.warnings.iter().any(|w| w.contains("paylaşımlı")));
        assert_eq!(plan.apply_ops().len(), 1);
        assert_eq!(plan.apply_ops()[0]["op"], "irq_affinity");
        assert_eq!(plan.apply_ops()[0]["cpus"], "0-3");
        assert!(plan.format_text().contains("--uygula"));

        // Paylaşımlı izin verilince iki hat da seçilir ve uyarı eklenir.
        let plan2 = plan_irq_move_with(&roots, &[0, 1, 2, 3], &IrqSelection::Gpu, true).unwrap();
        assert_eq!(plan2.selected, 2);
        assert!(plan2
            .warnings
            .iter()
            .any(|w| w.contains("IRQ 18 paylaşımlı")));

        // Çevrimdışı CPU reddedilir.
        assert!(plan_irq_move_with(&roots, &[99], &IrqSelection::Gpu, false).is_err());

        // Zaten hedefte olan hat seçilmez.
        write(&roots.proc_root.join("irq/16/smp_affinity_list"), "0-3\n");
        let plan3 = plan_irq_move_with(&roots, &[0, 1, 2, 3], &IrqSelection::Irqs(vec![16]), false)
            .unwrap();
        assert_eq!(plan3.selected, 0);
        assert!(plan3.lines[0].reason.as_deref().unwrap().contains("zaten"));
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn explicit_irq_requires_readable_affinity() {
        let tmp = temp_dir("explicit");
        let roots = fixture_roots(&tmp, &[0, 1, 2, 3]);
        let err =
            plan_irq_move_with(&roots, &[0, 1], &IrqSelection::Irqs(vec![99]), false).unwrap_err();
        assert!(err.0.contains("smp_affinity_list"), "{err}");
        assert!(!proc_irq_affinity_path(&roots, 99).is_file());
        assert!(proc_irq_affinity_path(&roots, 16).is_file());
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn apply_plan_rolls_back_on_failure_and_marks_session() {
        let _lock = TEST_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let tmp = temp_dir("apply");
        let _guard = EnvGuard::set(&[("ABREK_STATE_DIR", tmp.to_string_lossy().to_string())]);
        let roots = fixture_roots(&tmp, &[0, 1, 2, 3, 4, 5, 6, 7]);
        let plan = plan_irq_move_with(&roots, &[0, 1, 2, 3], &IrqSelection::Gpu, false).unwrap();

        // Başarılı uygulama: oturum etkin, geri alma işlemi eski değeri taşır.
        let calls = std::cell::RefCell::new(Vec::<Vec<Value>>::new());
        let out = apply_plan_with(&plan, None, None, |ops| {
            calls.borrow_mut().push(ops.to_vec());
            Ok(())
        })
        .unwrap();
        assert_eq!(out.applied_lines, 1);
        assert_eq!(out.session.status, SessionStatus::Active);
        assert_eq!(calls.borrow().len(), 1);
        assert_eq!(calls.borrow()[0][0]["cpus"], "0-3");
        let restore_ops = session::pending_restore_ops(&out.session);
        assert_eq!(restore_ops[0]["cpus"], "0-7");

        // İlk çağrı hata, ikinci çağrı (geri alma) başarılı.
        let plan_b =
            plan_irq_move_with(&roots, &[2, 3], &IrqSelection::Irqs(vec![16]), false).unwrap();
        let calls = std::cell::RefCell::new(Vec::<Vec<Value>>::new());
        let err = apply_plan_with(&plan_b, None, None, |ops| {
            let n = calls.borrow().len();
            calls.borrow_mut().push(ops.to_vec());
            if n == 0 {
                Err("yazma reddedildi".into())
            } else {
                Ok(())
            }
        })
        .unwrap_err();
        assert!(err.0.contains("geri alındı"), "{err}");
        assert_eq!(calls.borrow().len(), 2);
        assert_eq!(calls.borrow()[1][0]["cpus"], "0-7");
        let sessions = session::list_sessions().unwrap();
        let failed = sessions
            .iter()
            .find(|s| s.status == SessionStatus::Failed)
            .expect("failed session");
        assert!(failed.notes.iter().any(|n| n.contains("geri alındı")));

        // Hem uygulama hem geri alma başarısız: oturum etkin kalır.
        let err = apply_plan_with(&plan_b, None, None, |_| Err("root yok".into())).unwrap_err();
        assert!(err.0.contains("kısmen"), "{err}");
        assert!(err.0.contains("geri-al --oturum"), "{err}");
        let active = session::list_sessions()
            .unwrap()
            .into_iter()
            .filter(|s| s.status == SessionStatus::Active)
            .count();
        // İlk başarılı oturum + son başarısız geri alma = 2 etkin
        assert_eq!(active, 2);

        // Seçili değişiklik yoksa uygulama reddedilir.
        write(&roots.proc_root.join("irq/16/smp_affinity_list"), "0-3\n");
        let empty = plan_irq_move_with(&roots, &[0, 1, 2, 3], &IrqSelection::Irqs(vec![16]), false)
            .unwrap();
        assert!(apply_plan_with(&empty, None, None, |_| Ok(())).is_err());
        let _ = fs::remove_dir_all(&tmp);
    }
}
