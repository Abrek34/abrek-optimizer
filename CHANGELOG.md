# Değişiklik Günlüğü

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
