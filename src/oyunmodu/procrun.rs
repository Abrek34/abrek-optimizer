//! GUI arka plan işleri için yakalanan çıktılı, iptal edilebilir komut yürütücü.
//!
//! `oyunmodu` CLI'si komutları terminal stdio'suyla çalıştırır; GUI panelleri ise
//! çıktıyı arayüzde göstermek ve çalışan komutu güvenle durdurabilmek için bu
//! yardımcıyı kullanır:
//! - stdout ve stderr ayrı okuyucu iş parçacıklarıyla satır satır yakalanır,
//! - çocuk süreç kendi süreç grubunda (`setpgid`) başlatılır; iptal isteği önce
//!   gruba `SIGTERM`, 2 saniye içinde sonlanmazsa `SIGKILL` gönderir,
//! - isteğe bağlı periyodik `on_tick` geri çağrısı, komut sessizken de
//!   (ör. gözlem örneklemesi) düzenli aralıklarla çalışır.
//!
//! Hiçbir kabuk yorumu yapılmaz; `argv` doğrudan çalıştırılır. Bu modül sistem
//! ayarı değiştirmez; root yetkisi kullanmaz.

use std::io::Read;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

const WAIT_SLICE: Duration = Duration::from_millis(30);
const CANCEL_GRACE: Duration = Duration::from_millis(2000);
const EXIT_DRAIN: Duration = Duration::from_millis(150);
const MAX_PENDING_BYTES: usize = 16 * 1024;

/// Çalışan komutun sonucu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CaptureOutcome {
    /// Normal çıkış kodu; sinyalle sonlandıysa `128 + sinyal`.
    pub exit_code: i32,
    /// Komut iptal bayrağıyla durduruldu mu.
    pub cancelled: bool,
}

enum Chunk {
    Stdout(Vec<u8>),
    Stderr(Vec<u8>),
}

fn spawn_reader<R: Read + Send + 'static>(mut reader: R, stderr: bool, tx: mpsc::Sender<Chunk>) {
    let _ = std::thread::Builder::new()
        .name("abrek-procrun-reader".into())
        .spawn(move || {
            let mut buf = [0u8; 4096];
            loop {
                match reader.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        let chunk = if stderr {
                            Chunk::Stderr(buf[..n].to_vec())
                        } else {
                            Chunk::Stdout(buf[..n].to_vec())
                        };
                        if tx.send(chunk).is_err() {
                            break;
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(_) => break,
                }
            }
        });
}

fn feed_bytes(bytes: &[u8], pending: &mut Vec<u8>, on_line: &mut impl FnMut(String)) {
    pending.extend_from_slice(bytes);
    loop {
        if let Some(pos) = pending.iter().position(|&b| b == b'\n') {
            let mut line: Vec<u8> = pending.drain(..=pos).collect();
            line.pop();
            if line.last() == Some(&b'\r') {
                line.pop();
            }
            on_line(String::from_utf8_lossy(&line).into_owned());
        } else if pending.len() >= MAX_PENDING_BYTES {
            let line = std::mem::take(pending);
            on_line(String::from_utf8_lossy(&line).into_owned());
        } else {
            break;
        }
    }
}

fn flush_pending(pending: &mut Vec<u8>, on_line: &mut impl FnMut(String)) {
    if pending.is_empty() {
        return;
    }
    let mut line = std::mem::take(pending);
    if line.last() == Some(&b'\r') {
        line.pop();
    }
    on_line(String::from_utf8_lossy(&line).into_owned());
}

fn deliver(chunk: Chunk, pending: &mut [Vec<u8>; 2], on_line: &mut impl FnMut(String)) {
    match chunk {
        Chunk::Stdout(bytes) => feed_bytes(&bytes, &mut pending[0], on_line),
        Chunk::Stderr(bytes) => feed_bytes(&bytes, &mut pending[1], on_line),
    }
}

fn signal_process_group(pgid: i32, pid: i32, sig: i32) {
    unsafe {
        if pgid > 0 {
            libc::kill(-pgid, sig);
        }
        if pid > 0 {
            libc::kill(pid, sig);
        }
    }
}

/// `argv` komutunu yakalanan stdout/stderr ile çalıştırır.
///
/// `cancel` true olduğunda çocuk süreç grubu sonlandırılır ve sonuç
/// `cancelled: true` olur. `tick_interval` verilirse komut sessizken de en geç
/// bu aralıkta bir `on_tick` çağrılır (gözlem örneklemesi için).
pub fn run_captured<L, T>(
    argv: &[String],
    cancel: &AtomicBool,
    tick_interval: Option<Duration>,
    mut on_line: L,
    mut on_tick: T,
) -> Result<CaptureOutcome, String>
where
    L: FnMut(String),
    T: FnMut(),
{
    if argv.is_empty() || argv[0].is_empty() {
        return Err("Çalıştırılacak komut boş.".into());
    }
    if argv.iter().any(|a| a.contains('\0')) {
        return Err("Komut argümanı NUL karakteri içeremez.".into());
    }
    if cancel.load(Ordering::SeqCst) {
        return Ok(CaptureOutcome {
            exit_code: 128 + libc::SIGTERM,
            cancelled: true,
        });
    }
    let mut cmd = Command::new(&argv[0]);
    cmd.args(&argv[1..])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    unsafe {
        cmd.pre_exec(|| {
            if libc::setpgid(0, 0) != 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Komut başlatılamadı ({}): {e}", argv[0]))?;
    let pid = child.id() as i32;
    let pgid = pid;
    let (chunk_tx, chunk_rx) = mpsc::channel::<Chunk>();
    if let Some(out) = child.stdout.take() {
        spawn_reader(out, false, chunk_tx.clone());
    }
    if let Some(err) = child.stderr.take() {
        spawn_reader(err, true, chunk_tx.clone());
    }
    drop(chunk_tx);

    let mut pending = [Vec::new(), Vec::new()];
    let mut channel_open = true;
    let mut cancelled = false;
    let mut term_sent: Option<Instant> = None;
    let mut kill_sent = false;
    let mut next_tick = tick_interval.map(|d| Instant::now() + d);
    let mut status = None;

    while status.is_none() {
        if channel_open {
            match chunk_rx.recv_timeout(WAIT_SLICE) {
                Ok(chunk) => {
                    deliver(chunk, &mut pending, &mut on_line);
                    while let Ok(extra) = chunk_rx.try_recv() {
                        deliver(extra, &mut pending, &mut on_line);
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => channel_open = false,
            }
        } else {
            std::thread::sleep(Duration::from_millis(20));
        }

        if let (Some(interval), Some(next)) = (tick_interval, next_tick.as_mut()) {
            let now = Instant::now();
            if now >= *next {
                on_tick();
                *next = Instant::now() + interval;
            }
        }

        if cancel.load(Ordering::SeqCst) && !cancelled {
            cancelled = true;
            term_sent = Some(Instant::now());
            signal_process_group(pgid, pid, libc::SIGTERM);
        }
        if let Some(sent) = term_sent {
            if !kill_sent && sent.elapsed() >= CANCEL_GRACE {
                kill_sent = true;
                signal_process_group(pgid, pid, libc::SIGKILL);
            }
        }
        match child.try_wait() {
            Ok(Some(st)) => status = Some(st),
            Ok(None) => {}
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("Komut durumu okunamadı: {e}"));
            }
        }
    }
    let status = status.expect("döngü çıkışında süreç durumu olmalı");
    if cancelled {
        // Grupta kalmış yardımcı/alt süreçleri de temizle (grup boşsa ESRCH).
        unsafe {
            libc::kill(-pgid, libc::SIGKILL);
        }
    }

    // Çıkış sonrası okuyucuların kalan tamponu boşaltması için kısa süre tanı.
    let drain_deadline = Instant::now() + EXIT_DRAIN;
    while channel_open && Instant::now() < drain_deadline {
        match chunk_rx.recv_timeout(Duration::from_millis(10)) {
            Ok(chunk) => deliver(chunk, &mut pending, &mut on_line),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                channel_open = false;
            }
        }
    }
    while let Ok(chunk) = chunk_rx.try_recv() {
        deliver(chunk, &mut pending, &mut on_line);
    }
    flush_pending(&mut pending[0], &mut on_line);
    flush_pending(&mut pending[1], &mut on_line);

    let exit_code = match status.code() {
        Some(code) => code,
        None => 128 + status.signal().unwrap_or(0),
    };
    Ok(CaptureOutcome {
        exit_code,
        cancelled,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    fn argv(parts: &[&str]) -> Vec<String> {
        parts.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn captures_stdout_stderr_and_exit_code() {
        let cmd = argv(&[
            "/bin/sh",
            "-c",
            "echo satir1; echo hata >&2; printf 'son'; exit 7",
        ]);
        let lines = Arc::new(Mutex::new(Vec::new()));
        let lines_cb = Arc::clone(&lines);
        let out = run_captured(
            &cmd,
            &AtomicBool::new(false),
            None,
            move |line| lines_cb.lock().unwrap().push(line),
            || {},
        )
        .unwrap();
        assert_eq!(out.exit_code, 7);
        assert!(!out.cancelled);
        let lines = lines.lock().unwrap();
        assert!(lines.iter().any(|l| l == "satir1"), "satırlar: {lines:?}");
        assert!(lines.iter().any(|l| l == "hata"), "satırlar: {lines:?}");
        assert!(lines.iter().any(|l| l == "son"), "satırlar: {lines:?}");
    }

    #[test]
    fn cancel_terminates_process_group_and_reports_cancelled() {
        let cmd = argv(&["/bin/sh", "-c", "echo $$; exec sleep 30"]);
        let cancel = Arc::new(AtomicBool::new(false));
        let cancel_cb = Arc::clone(&cancel);
        let seen_pid = Arc::new(Mutex::new(None::<i32>));
        let seen_cb = Arc::clone(&seen_pid);
        let start = Instant::now();
        let out = run_captured(
            &cmd,
            cancel.as_ref(),
            None,
            move |line| {
                if let Ok(pid) = line.trim().parse::<i32>() {
                    *seen_cb.lock().unwrap() = Some(pid);
                    cancel_cb.store(true, Ordering::SeqCst);
                }
            },
            || {},
        )
        .unwrap();
        assert!(out.cancelled);
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "iptal çok yavaş: {:?}",
            start.elapsed()
        );
        let pid = seen_pid.lock().unwrap().expect("PID yakalanamadı");
        let alive = std::fs::read_to_string(format!("/proc/{pid}/stat"))
            .ok()
            .and_then(|t| {
                t.rsplit_once(')')
                    .and_then(|(_, rest)| rest.trim_start().chars().next())
            })
            .is_some_and(|state| state != 'Z');
        assert!(!alive, "çocuk süreç hâlâ çalışıyor (PID {pid})");
    }

    #[test]
    fn already_cancelled_does_not_spawn_and_bad_argv_errors() {
        let cmd = argv(&["/bin/true"]);
        let out = run_captured(&cmd, &AtomicBool::new(true), None, |_| {}, || {}).unwrap();
        assert!(out.cancelled);
        assert_eq!(out.exit_code, 128 + libc::SIGTERM);

        let err = run_captured(&[], &AtomicBool::new(false), None, |_| {}, || {}).unwrap_err();
        assert!(!err.is_empty());
        let missing = argv(&["/nonexistent-abrek-command"]);
        let err = run_captured(&missing, &AtomicBool::new(false), None, |_| {}, || {}).unwrap_err();
        assert!(err.contains("başlatılamadı"), "hata: {err}");
    }

    #[test]
    fn tick_callback_runs_while_command_is_silent() {
        let cmd = argv(&["/bin/sh", "-c", "sleep 0.25"]);
        let ticks = Arc::new(Mutex::new(0usize));
        let ticks_cb = Arc::clone(&ticks);
        let out = run_captured(
            &cmd,
            &AtomicBool::new(false),
            Some(Duration::from_millis(50)),
            |_| {},
            move || {
                *ticks_cb.lock().unwrap() += 1;
            },
        )
        .unwrap();
        assert_eq!(out.exit_code, 0);
        let ticks = *ticks.lock().unwrap();
        assert!(ticks >= 2, "beklenen en az 2 tik, gelen {ticks}");
    }
}
