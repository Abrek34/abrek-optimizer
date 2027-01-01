# Değişiklik Günlüğü

## [Yayınlanmadı] — P0 düzeltmeleri + oyunmodu 1. aşama

### Eklenenler

- **oyunmodu 1. aşama — kıyaslama** (`src/oyunmodu/bench.rs`,
  `src/bin/oyunmodu.rs`):
  - `oyunmodu analiz <csv> [--isinma S] [--log-araligi-ms MS] [--json]`: MangoHud CSV
    ayrıştırma (başlık korunur, `;`/sekme/virgül ve tırnaklı ondalık virgül), kare
    (`log_interval=0`) ve zaman (`>0`, `elapsed` farkı) ağırlıklandırma, ısınma kesimi,
    ağırlıklı ortalama FPS / p50-p95-p99 frametime / %1 ve %0,1 low / ağırlıklı CPU-GPU
    yükü. `frametime` eksik veya bozuksa sessiz geri dönüş yok; `1000/fps` türetmesi
    `frametime_derived` ve uyarıyla bildirilir. Geçersiz satırlar sayılır ve raporlanır.
  - `oyunmodu kiyasla baslat|ekle|rapor|listele`: ham logları ve meta verileri
    `$ABREK_STATE_DIR/oyunmodu/rounds/<tur>/` altında arşivler; SHA-256 bütünlük
    doğrulaması (harici bağımlılık olmadan yerel uygulama), otomatik sıra numarası,
    ayar hash'i, kernel/OS/MangoHud sürümleri (+ `--surum k=v`).
  - İstatistiksel karar: en az 7 geçerli koşu/faz, dönüşümlü sıra (en fazla 2 ardışık
    aynı faz), deterministik bootstrap %95 GA (10.000 yeniden örnekleme), baseline
    CV'sinden MDE (`2.801585 × CV% × sqrt(2/n)`), ilan edilen eşik ile MDE'nin
    maksimumu; geçersiz/tahrif edilmiş koşular sebebiyle dışlanır. Kazanç için ortalama
    FPS ve %1 low birlikte kazanç göstermeli; herhangi bir birincil gerilemede sonuç
    gerilemedir; %0,1 low yalnızca bilgidir.
  - Ayrı doğrulama turu (`rapor --tur <birincil> --dogrulama <tur>`): oyun/appid/sahne/
    ayar hash'i/çözünürlük/log aralığı/ısınma/eşik/sürüm uyumu ve aynı yön şartı;
    doğrulama yoksa kazanç/gerileme `ön sonuç — doğrulama gerekli` olarak kalır.
  - Komut takma adları: `analyze`, `compare`; `kiyasla --help` alt komutları listeler.
  - Testler: SHA-256 vektörleri, kare/zaman modu, ısınma, eksik/bozuk frametime
    uyarıları, sıfır fark gürültüsünde belirsizlik, enjekte edilmiş kazanç/gerileme,
    yetersiz/sıra dışı koşular, tahrif edilmiş log dışlama, doğrulama akışı ve
    uyuşmayan doğrulama reddi (10 yeni birim testi); `analiz` ve `kiyasla` için uçtan
    uca CLI testleri (toplam 134 birim + 9 CLI testi).

### Değişenler ve düzeltmeler

- **GUI FPS karşılaştırması** (`core::fpslog`): tek çiftlik sabit eşikli sonuç artık
  "sezgisel … doğrulanmadı" olarak etiketlenir ve istatistiksel kanıt için
  `oyunmodu kiyasla`'ya yönlendirir; istatistiksel iddia olarak sunulmaz.
- **Öneri metinleri** (`core::gameopt::recommendations`): ölçülmemiş kazanç iddiaları
  yumuşatıldı (CPU governor, scx_bpfland, TCP BBR+fq, AMD 3D V-Cache, PipeWire RT
  kalıcı ve ses odaklı/FPS kapsamı dışı). `ananicy-cpp` önerisi GameMode ile çelişmeyecek
  şekilde düzeltildi: GameMode varken ve ananicy aktifken kapatma, GameMode yokken ve
  kapalıyken açma önerilir; test eklendi.
- `Cargo.toml`: `default-run = "abrek-optimizer"` eklendi.
- `scripts/check.sh` ve CI: `--locked` clippy/test/build, kabuk sözdizimi, `analiz`
  duman testi ve `kiyasla --help` kontrolü; `oyunmodu` keşif metni 1. aşamaya işaret eder.
- `README.md`: 1. aşama iş akışı, istatistik kuralları, arşiv dizini ve test notları.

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
