//! Ölçüm tabanlı oyun performansı yardımcısı (`oyunmodu`) çekirdeği.
//!
//! Aşamalar:
//! 0. keşif (bu sürümde): [`discover`] — salt okunur sistem raporu
//! 1. kıyaslama: MangoHud CSV analizi (planlanan)
//! 2. geri alma/gözetmen (planlanan)
//! 4. izleme (`olc`) (planlanan)
//! 5. ayırma (`run`) (planlanan)
//! 6. IRQ yönlendirme (planlanan)
//!
//! Kural: ölçülmemiş kazanç iddia edilmez; sistem değiştirilmeden önce eski
//! değerler kaydedilir ve her değişiklik geri alınabilir olur.

pub mod discover;
pub mod irq;
pub mod topology;
