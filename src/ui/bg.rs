//! Ana penceredeki ağır işler için küçük kanal tabanlı arka plan iş yuvası.
//!
//! Aynı anda yalnızca bir iş çalıştırılır; root onayı (`pkexec`) veya uzun
//! süren dosya işlemleri sırasında arayüz yanıt vermeye devam eder. Sonuçlar
//! `poll` ile ana iş parçacığında toplanır.

use std::sync::mpsc;

use crate::i18n;
use std::time::{Duration, Instant};

/// Tek bir arka plan işini izler.
pub struct BackgroundJob<T> {
    rx: Option<mpsc::Receiver<T>>,
    label: Option<String>,
    started: Option<Instant>,
}

impl<T> Default for BackgroundJob<T> {
    fn default() -> Self {
        Self {
            rx: None,
            label: None,
            started: None,
        }
    }
}

impl<T: Send + 'static> BackgroundJob<T> {
    pub fn new() -> Self {
        Self::default()
    }

    /// Bir iş sürüyorsa `true` döner.
    pub fn is_busy(&self) -> bool {
        self.rx.is_some()
    }

    /// Çalışan işin etiketi (varsa).
    pub fn label(&self) -> Option<&str> {
        self.label.as_deref()
    }

    /// Çalışan işin başlangıcından bu yana geçen süre.
    pub fn elapsed(&self) -> Option<Duration> {
        self.started.map(|t| t.elapsed())
    }

    /// İşi arka plan iş parçacığında başlatır. Başka bir iş sürüyorsa hata döner.
    pub fn start<F>(&mut self, label: impl Into<String>, job: F) -> Result<(), String>
    where
        F: FnOnce() -> T + Send + 'static,
    {
        if self.rx.is_some() {
            return Err(i18n::tr("Başka bir arka plan işlemi sürüyor."));
        }
        let (tx, rx) = mpsc::channel();
        let label = label.into();
        self.rx = Some(rx);
        self.label = Some(label.clone());
        self.started = Some(Instant::now());
        let spawned = std::thread::Builder::new()
            .name("abrek-bg-job".into())
            .spawn(move || {
                let value = job();
                let _ = tx.send(value);
            });
        if let Err(e) = spawned {
            self.rx = None;
            self.label = None;
            self.started = None;
            return Err(i18n::tr_with(
                "Arka plan işi başlatılamadı: {e}",
                &[("e", &e.to_string())],
            ));
        }
        Ok(())
    }

    /// Tamamlanan işi alır. İş sürüyorsa `None`; sonuç hazırsa etiketi ve
    /// sonucu döner. İş parçacığı sonuç göndermeden kapandıysa `Err(etiket)`
    /// döner (ör. panik).
    pub fn poll(&mut self) -> Option<Result<(String, T), String>> {
        let rx = self.rx.as_ref()?;
        match rx.try_recv() {
            Ok(value) => {
                let label = self.label.take().unwrap_or_default();
                self.rx = None;
                self.started = None;
                Some(Ok((label, value)))
            }
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => {
                let label = self.label.take().unwrap_or_default();
                self.rx = None;
                self.started = None;
                Some(Err(label))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    #[test]
    fn job_runs_in_background_and_reports_label_and_value() {
        let mut slot: BackgroundJob<u32> = BackgroundJob::new();
        assert!(!slot.is_busy());
        let gate = Arc::new(AtomicBool::new(false));
        let gate2 = Arc::clone(&gate);
        slot.start("deneme", move || {
            while !gate2.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(5));
            }
            42
        })
        .unwrap();
        assert!(slot.is_busy());
        assert_eq!(slot.label(), Some("deneme"));
        assert!(slot.poll().is_none(), "iş kapı açılmadan bitmemeli");
        gate.store(true, Ordering::SeqCst);
        let deadline = Instant::now() + Duration::from_secs(3);
        let got = loop {
            if let Some(res) = slot.poll() {
                break res;
            }
            assert!(Instant::now() < deadline, "iş zamanında bitmedi");
            std::thread::sleep(Duration::from_millis(5));
        };
        let (label, value) = got.unwrap();
        assert_eq!(label, "deneme");
        assert_eq!(value, 42);
        assert!(!slot.is_busy());
        assert_eq!(slot.label(), None);
        assert!(slot.poll().is_none());
    }

    #[test]
    fn only_one_job_runs_at_a_time() {
        let mut slot: BackgroundJob<()> = BackgroundJob::new();
        let (tx, rx) = mpsc::channel::<()>();
        slot.start("ilk", move || {
            let _ = rx.recv();
        })
        .unwrap();
        let err = slot.start("ikinci", || {}).unwrap_err();
        assert!(err.contains("sürüyor"), "{err}");
        assert_eq!(slot.label(), Some("ilk"));
        let _ = tx.send(());
        let deadline = Instant::now() + Duration::from_secs(3);
        while slot.is_busy() && Instant::now() < deadline {
            let _ = slot.poll();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(!slot.is_busy());
        // İş bitince yeni iş başlatılabilir.
        slot.start("ikinci", || {}).unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        while slot.is_busy() && Instant::now() < deadline {
            let _ = slot.poll();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(!slot.is_busy());
    }

    #[test]
    fn disconnected_worker_is_reported_as_error() {
        let mut slot: BackgroundJob<u32> = BackgroundJob::new();
        slot.start("panik", || panic!("kasıtlı test paniği"))
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        let got = loop {
            if let Some(res) = slot.poll() {
                break res;
            }
            assert!(Instant::now() < deadline, "iş zamanında bitmedi");
            std::thread::sleep(Duration::from_millis(5));
        };
        assert!(got.is_err());
        assert!(!slot.is_busy());
    }
}
