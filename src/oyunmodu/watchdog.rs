//! 2. aşama — Gözetmen (watchdog).
//!
//! Geçici değişiklik uygulanmış bir komutu çalıştırırken normal çıkışta, hata
//! durumunda ve yakalanabilir sinyallerde (SIGINT, SIGTERM, SIGHUP) geri almayı
//! garanti eder.
//!
//! Tasarım:
//! - Ana iş parçacığı bu sinyalleri bloklar; çocuk komut `pre_exec` içinde
//!   sinyalleri açar (Ctrl-C oyuna/komuta ulaşır).
//! - Ayrı bir gözetmen iş parçacığı `sigtimedwait` ile sinyal bekler. Sinyal
//!   gelirse geri alma yürütücüsünü tam olarak bir kez çalıştırır ve sinyali
//!   varsayılan davranışıyla yeniden yükseltir (çıkış kodu 128+sinyal).
//! - Ana iş parçacığı çocuk çıkınca aynı `RestoreOnce` üzerinden geri almayı
//!   çalıştırır; böylece geri alma hiçbir yarış durumunda iki kez çağrılmaz.
//! - SIGKILL veya süreç çökmesi yakalanamaz; bu durumda oturum kaydı etkin
//!   kalır, `oyunmodu oturum` bunu `stale` olarak gösterir ve `geri-al` ile
//!   elle geri alınır.

use std::fs::File;
use std::os::fd::FromRawFd;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Arc, Mutex};

const GUARDED_SIGNALS: [libc::c_int; 3] = [libc::SIGINT, libc::SIGTERM, libc::SIGHUP];
const WAIT_SLICE_MS: i64 = 50;

fn guarded_signal_set() -> libc::sigset_t {
    let mut set: libc::sigset_t = unsafe { std::mem::zeroed() };
    unsafe {
        libc::sigemptyset(&mut set);
        for sig in GUARDED_SIGNALS {
            libc::sigaddset(&mut set, sig);
        }
    }
    set
}

#[derive(Debug, Default)]
struct RestoreState {
    done: bool,
    result: Option<Result<(), String>>,
}

/// Geri alma işlemini yarış durumlarına karşı yalnızca bir kez çalıştırır.
#[derive(Debug, Default)]
pub struct RestoreOnce {
    state: Mutex<RestoreState>,
}

impl RestoreOnce {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_done(&self) -> bool {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).done
    }

    /// İlk çağrıda `f` çalıştırılır ve sonucu saklanır; sonraki çağrılar aynı
    /// sonucu döndürür. `f` asla iki kez çağrılmaz.
    pub fn run(&self, f: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if st.done {
            return st
                .result
                .clone()
                .unwrap_or_else(|| Err("geri alma sonucu kaydedilmedi".into()));
        }
        let res = f();
        st.done = true;
        st.result = Some(res.clone());
        res
    }
}

/// Sinyal maskesini bloklayan ve kapsam bitince eski maskeyi geri yükleyen koruma.
struct SignalMaskGuard {
    old: libc::sigset_t,
    active: bool,
}

impl SignalMaskGuard {
    fn block_guarded() -> Result<Self, String> {
        let set = guarded_signal_set();
        let mut old: libc::sigset_t = unsafe { std::mem::zeroed() };
        let rc = unsafe { libc::pthread_sigmask(libc::SIG_BLOCK, &set, &mut old) };
        if rc != 0 {
            return Err(format!(
                "Sinyal maskesi ayarlanamadı: {}",
                std::io::Error::from_raw_os_error(rc)
            ));
        }
        Ok(Self { old, active: true })
    }

    fn restore(&mut self) {
        if self.active {
            let rc = unsafe {
                libc::pthread_sigmask(libc::SIG_SETMASK, &self.old, std::ptr::null_mut())
            };
            if rc == 0 {
                self.active = false;
            }
        }
    }
}

impl Drop for SignalMaskGuard {
    fn drop(&mut self) {
        self.restore();
    }
}

/// `--json` modunda komutun stdout'unu stderr'e yönlendirmek için güvenli bir
/// `Stdio` kopyası üretir; böylece JSON çıktısı komut çıktısıyla karışmaz.
pub fn stderr_stdio() -> Result<Stdio, String> {
    let fd = unsafe { libc::dup(libc::STDERR_FILENO) };
    if fd < 0 {
        return Err(format!(
            "stderr kopyalanamadı: {}",
            std::io::Error::last_os_error()
        ));
    }
    let file = unsafe { File::from_raw_fd(fd) };
    Ok(Stdio::from(file))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuardedOutcome {
    pub exit_code: u8,
    pub restore: Result<(), String>,
}

/// `command` komutunu gözetim altında çalıştırır. Dönen `restore` sonucu,
/// komut normal şekilde sonlandığında geri almanın başarılı olup olmadığını
/// bildirir. Sinyal gelirse süreç, geri alma denendikten sonra sinyalin
/// varsayılan davranışıyla sonlanır (bu durumda fonksiyon geri dönmez).
pub fn run_guarded_command<F>(
    command: &[String],
    restore_once: Arc<RestoreOnce>,
    restore: F,
    redirect_stdout_to_stderr: bool,
) -> Result<GuardedOutcome, String>
where
    F: Fn() -> Result<(), String> + Send + Sync + 'static,
{
    if command.is_empty() || command[0].is_empty() {
        return Err("Çalıştırılacak komut boş.".into());
    }
    let mut mask = SignalMaskGuard::block_guarded()?;
    let mut cmd = Command::new(&command[0]);
    cmd.args(&command[1..]);
    if redirect_stdout_to_stderr {
        cmd.stdout(stderr_stdio()?);
    }
    unsafe {
        cmd.pre_exec(|| {
            let set = guarded_signal_set();
            let rc = libc::sigprocmask(libc::SIG_UNBLOCK, &set, std::ptr::null_mut());
            if rc != 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }

    let restore_fn = Arc::new(restore);
    // Sinyaller bu iş parçacığında bloklu olduğundan çocuk başlatılırken gelen
    // sinyaller beklemede kalır; gözetmen iş parçacığı hemen ardından başlar.
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            mask.restore();
            return Err(format!("Komut başlatılamadı ({}): {e}", command[0]));
        }
    };
    let stop = Arc::new(AtomicBool::new(false));
    let stop_thread = Arc::clone(&stop);
    let child_pid = Arc::new(AtomicI32::new(child.id() as i32));
    let child_pid_thread = Arc::clone(&child_pid);
    let restore_thread = Arc::clone(&restore_once);
    let restore_signal = Arc::clone(&restore_fn);
    let thread = match std::thread::Builder::new()
        .name("abrek-oyunmodu-watchdog".into())
        .spawn(move || {
            let set = guarded_signal_set();
            loop {
                if stop_thread.load(Ordering::SeqCst) {
                    break;
                }
                let ts = libc::timespec {
                    tv_sec: 0,
                    tv_nsec: WAIT_SLICE_MS * 1_000_000,
                };
                let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
                let rc = unsafe { libc::sigtimedwait(&set, &mut info, &ts) };
                if rc > 0 {
                    if stop_thread.load(Ordering::SeqCst) {
                        break;
                    }
                    // Sinyal yalnızca sarmalayıcıya geldiyse (ör. `kill -TERM <pid>`)
                    // çocuğa da ilet; aksi halde oyun arka planda çalışmaya devam eder.
                    let pid = child_pid_thread.load(Ordering::SeqCst);
                    if pid > 0 {
                        unsafe {
                            libc::kill(pid, rc);
                        }
                    }
                    if let Err(e) = restore_thread.run(|| restore_signal.as_ref()()) {
                        eprintln!("GÖZETMEN: geri alma başarısız: {e}");
                    }
                    // sigtimedwait başarıda sinyal numarasını döndürür.
                    unsafe {
                        libc::signal(rc, libc::SIG_DFL);
                        libc::raise(rc);
                    }
                    // raise varsayılan davranışla sonlanmadıysa (beklenmez):
                    std::process::exit(128 + rc);
                }
                // rc < 0: zaman aşımı (EAGAIN) veya kesilme (EINTR); yeniden dene.
            }
        }) {
        Ok(t) => t,
        Err(e) => {
            let _ = child.kill();
            let _ = child.wait();
            mask.restore();
            return Err(format!("Gözetmen iş parçacığı başlatılamadı: {e}"));
        }
    };

    let wait_res = child.wait();
    let restore_res = restore_once.run(|| restore_fn.as_ref()());
    stop.store(true, Ordering::SeqCst);
    let _ = thread.join();
    mask.restore();

    let status = wait_res.map_err(|e| format!("Komut beklenemedi: {e}"))?;
    let exit_code = match status.code() {
        Some(code) => (code & 0xff) as u8,
        None => {
            let sig = status.signal().unwrap_or(0).clamp(0, 127);
            128u8.saturating_add(sig as u8)
        }
    };
    Ok(GuardedOutcome {
        exit_code,
        restore: restore_res,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    use std::time::Duration;

    #[test]
    fn restore_once_runs_exactly_one_time_and_caches_result() {
        let once = RestoreOnce::new();
        let calls = AtomicUsize::new(0);
        assert!(!once.is_done());
        let first = once.run(|| {
            calls.fetch_add(1, Ordering::SeqCst);
            Ok(())
        });
        assert!(first.is_ok());
        assert!(once.is_done());
        let second = once.run(|| {
            calls.fetch_add(1, Ordering::SeqCst);
            Err("ikinci çağrı çalışmamalı".into())
        });
        assert!(second.is_ok());
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn restore_once_caches_failure_and_is_thread_safe() {
        let once = Arc::new(RestoreOnce::new());
        let calls = Arc::new(AtomicUsize::new(0));
        let barrier = Arc::new(std::sync::Barrier::new(4));
        let mut handles = Vec::new();
        for _ in 0..4 {
            let once = Arc::clone(&once);
            let calls = Arc::clone(&calls);
            let barrier = Arc::clone(&barrier);
            handles.push(std::thread::spawn(move || {
                barrier.wait();
                once.run(|| {
                    calls.fetch_add(1, Ordering::SeqCst);
                    std::thread::sleep(Duration::from_millis(5));
                    Err("yardımcı yok".into())
                })
            }));
        }
        for h in handles {
            let res = h.join().unwrap();
            assert_eq!(res, Err("yardımcı yok".to_string()));
        }
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn guarded_command_restores_even_for_nonzero_exit() {
        let once = Arc::new(RestoreOnce::new());
        let ran = Arc::new(AtomicBool::new(false));
        let ran2 = Arc::clone(&ran);
        let out = run_guarded_command(
            &["sh".into(), "-c".into(), "exit 7".into()],
            once,
            move || {
                ran2.store(true, Ordering::SeqCst);
                Ok(())
            },
            false,
        )
        .unwrap();
        assert_eq!(out.exit_code, 7);
        assert!(out.restore.is_ok());
        assert!(ran.load(Ordering::SeqCst));
    }

    #[test]
    fn guarded_command_spawn_error_does_not_restore() {
        let once = Arc::new(RestoreOnce::new());
        let calls = Arc::new(AtomicUsize::new(0));
        let calls2 = Arc::clone(&calls);
        let err = run_guarded_command(
            &["/nonexistent/abrek-komut".into()],
            Arc::clone(&once),
            move || {
                calls2.fetch_add(1, Ordering::SeqCst);
                Ok(())
            },
            false,
        )
        .unwrap_err();
        assert!(err.contains("başlatılamadı"), "{err}");
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert!(!once.is_done());
    }
}
