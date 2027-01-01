//! Ölçüm tabanlı oyun performansı yardımcısı (`oyunmodu`) çekirdeği.
//!
//! Aşamalar:
//! 0. keşif: [`discover`] — salt okunur sistem raporu
//! 1. kıyaslama: [`bench`] — MangoHud CSV analizi, koşu arşivi ve istatistiksel karşılaştırma
//! 2. geri alma/gözetmen (planlanan)
//! 4. izleme (`olc`) (planlanan)
//! 5. ayırma (`run`) (planlanan)
//! 6. IRQ yönlendirme (planlanan)
//!
//! Kural: ölçülmemiş kazanç iddia edilmez; sistem değiştirilmeden önce eski
//! değerler kaydedilir ve her değişiklik geri alınabilir olur.

pub mod bench;
pub mod discover;
pub mod irq;
pub mod topology;
