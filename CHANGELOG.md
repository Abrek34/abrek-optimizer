# Değişiklik Günlüğü

## [0.5.1] — Görsel yenileme + oyunmodu 0. aşama (2027-01-01)

### Eklenenler

- **`oyunmodu` CLI'si** (`src/bin/oyunmodu.rs`, `src/oyunmodu/`): ölçüm tabanlı oyun
  performansı yardımcısı; bu sürümde 0. aşama `oyunmodu kesif [--json]` hazır.
  Salt okunur keşif raporu: CPU topolojisi (SMT, hibrit P/E, AMD X3D, L3 paylaşımı),
  PCI GPU'lar ve `/proc/interrupts` kategori/paylaşılan hat özeti, cgroup v2 + cpuset,
  `sched_ext` durumu ve kurulu `scx_*` araçları, `irqbalance`, GameMode/MangoHud/
  Gamescope, Steam dizinleri, araç envanteri, bulgular ve CPU-GPU darboğaz ölçüm planı.
- **GUI — Oyun Modu → Sistem Analizi**: 0. aşama keşif raporunu kartlar, durum
  etiketleri ve tablolarla gösteren, `Yenile` ile tazelenebilen salt okunur sekme.
- **Görsel yenileme**: sol gezinme çubuğu (logo, aktif sekme vurgusu, alt kısımda
  dil/hızlı arama/hakkında), kart tabanlı sayfa düzeni, eşit boyutlu metrik kartları,
  pill durum etiketleri ve alt durum çubuğu; koyu yüksek kontrastlı palet ve yuvarlatılmış
  çerçeveler `ui/theme.rs` içinde merkezîleştirildi. Pencere 1200×720'ye göre ayarlandı.
- **Yazı tipi yedeği**: gömülü egui yazı tiplerinde olmayan ok/işaret glifleri (→, ✓, ✗, ●)
  için sistemde bulunuyorsa DejaVu Sans / Noto Symbols yedek olarak yüklenir.
- Testler: topoloji, IRQ ve keşif raporu için 13 yeni birim testi; `oyunmodu` için
  uçtan uca CLI testleri (toplam 123 birim + 7 CLI testi).

### Değişenler

- `install.sh` artık `oyunmodu` ikilisini de kurar/kaldırır; dağıtım paketi her iki
  ikiliyi içerir; `scripts/check.sh` `oyunmodu --version`, `--help` ve `kesif --json`
  duman testlerini çalıştırır.
- `README.md` oyunmodu keşif komutu, rapor içeriği, kurulum ve test notlarıyla güncellendi.
- Yeni bağımlılık: `clap` (derive) — `oyunmodu` komut satırı ayrıştırması.

## [0.5.1] — Rust portu (2026)

Python/PySide6 **Abrek Optimizer v0.5.1** sürümünün Rust + `eframe/egui` portu.
Çekirdek davranış ve arayüz sekmeleri orijinal sürümle eşdeğerdir.

### Eklenenler

- **Rust çekirdeği** (`src/core/`): paket yöneticisi soyutlaması (pacman/apt/dnf/zypper),
  sistem temizleyici, XDG/systemd autostart, servis yönetimi, performans izleyici,
  doctor sağlık denetimi, güncelleme kontrolü, profiller, snapshot + geri yükleme,
  işlem geçmişi, trend grafiği, FPS log analizi, oyun sarmalayıcısı (`--game`),
  oyun profilleri/katalogu, tweak'ler, grafik ayarları ve shader önbelleği.
- **Ayrıcalıklı işlem modeli**: `privops` + `assets/privhelper.py`; `pkexec` ile
  çalışan root sahipli yardımcı, stdin üzerinden JSON istek, işlem beyaz listesi,
  shell kullanmadan argv yürütme ve fail-closed doğrulama.
- **Grafik arayüz**: egui ile 9 sekme (Özet, Paketler, Temizleme, Başlangıç,
  Performans, Oyun Modu, Oyunlar, Geçmiş, Rapor/Doctor); Oyun Modu alt sekmeleri
  (Öneriler, CPU/Güç, Bellek/Ağ, GPU/Masaüstü, Araçlar/Servisler, Profiller/Snapshot'lar);
  hızlı arama (Ctrl+K), dil seçimi, otomatik güncelleme denetimi (isteğe bağlı),
  sistem tepsisi olmadan bağımsız pencere.
- **CLI**: `--doctor [--json]`, `--version`, `--help`, `--check-update`,
  `--recover`, `--game <appid> <komut...>`.
- **Oyun katalogu**: 10 küratörlü oyun profili `assets/games.json` içine gömülü;
  Steam kütüphanesi tarama, başlatma seçenekleri oluşturucu/doğrulayıcı ve
  shader önbelleği analizi.
- **Kurulum ve paketleme**: `install.sh` (kullanıcı/sistem, yardımcı kurulumu,
  `--check-missing`, `--uninstall`, oyun araçları), `install-gui.sh`, `run.sh`,
  `.desktop` girdisi, ikon, `scripts/check.sh` ve GitHub Actions CI iş akışı.
- **Testler**: çekirdek modüller için birim testleri ve derlenmiş ikili için
  uçtan uca CLI testleri (`tests/cli.rs`).

### Düzeltmeler ve iyileştirmeler

- `profiles::load_all` bilinmeyen/bozuk alanları tolere eder; `save_all` geçici
  dosya + `rename` ile atomik yazar (bozuk dosya panik üretmez).
- `cleaner::is_protected` Python `Path.resolve()` (strict=False) davranışına
  uyacak şekilde var olmayan yolları ve kırık sembolik bağlantıları çözer;
  kırık bağlantılar hata üretmeden temizlenir.
- `gameopt` komutlarında kullanıcı girdisi (`governor`, `epp`, `sysctl`, `scx`,
  servis adı, X3D yolu vb.) argv/op alanlarında beyaz liste ile sanitize edilir.
- Apt `cascade` kaldırma komutundaki `exec` zinciri düzeltildi: paket adları
  shell betiğine gömülmeden argv olarak geçer ve `autoremove --purge` çalışır.
- Tüm yerel/ortam yolları `core::paths` üzerinden okunur (`ABREK_STATE_DIR`,
  `ABREK_CONFIG_DIR`, XDG değişkenleri); sabit kullanıcı yolları kaldırıldı.
- Ölü kod ve kullanılmayan bağımlılıklar (`open`, `image`) temizlendi; Clippy
  `-D warnings` ile uyarısız derlenir.

## [0.5.1] — Python/PySide6 (orijinal)

Orijinal Python sürümünün değişiklikleri için bkz. üst proje geçmişi
(`Abrek34/abrek-optimizer`, `v0.5.1` etiketi).
