//! Ölçüm tabanlı oyun performansı yardımcısı (`oyunmodu`) çekirdeği.
//!
//! Aşamalar:
//! 0. keşif: [`discover`] — salt okunur sistem raporu
//! 1. kıyaslama: [`bench`] — MangoHud CSV analizi, koşu arşivi ve istatistiksel karşılaştırma
//! 2. geri alma/gözetmen: [`session`] + [`watchdog`] — oturum kaydı, eski değerlere dönüş,
//!    sinyalde otomatik geri alma ve sahipsiz (`stale`) oturum tespiti
//! 4. izleme: [`monitor`] — `olc` salt okunur CPU/PSI/bellek/IRQ/frekans/sıcaklık gözlemi
//! 5. ayırma: [`isolate`] — `run` ile geçici `systemd-run --user --scope` cpuset izolasyonu
//! 6. IRQ yönlendirme: [`irqroute`] — plan, geçici `irq_affinity` uygulaması ve geri alma
//!
//! Kural: ölçülmemiş kazanç iddia edilmez; sistem değiştirilmeden önce eski
//! değerler kaydedilir ve her değişiklik geri alınabilir olur.
//!
//! Not: Aşama numaraları ürün planındaki adlandırmayı izler; ayrı bir 3. aşama
//! modülü yoktur.

use std::fmt;

/// `oyunmodu` katmanı için ortak hata türü.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OyunError(pub String);

impl fmt::Display for OyunError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl std::error::Error for OyunError {}

pub mod bench;
pub mod discover;
pub mod irq;
pub mod irqroute;
pub mod isolate;
pub mod monitor;
pub mod procrun;
pub mod session;
pub mod supervisor;
pub mod topology;
pub mod watchdog;
