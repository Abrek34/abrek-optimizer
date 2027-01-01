# Abrek Optimizer (Rust)

Linux için **sistem temizleme + paket yönetimi + performans izleme + oyun başına profil**
aracının Rust portu. Orijinal Python/PySide6 **Abrek Optimizer v0.5.1** sürümünün çekirdek
davranışını ve sekme yapısını `eframe/egui` tabanlı Rust uygulaması ve ölçüm tabanlı
`oyunmodu` komut satırı aracıyla sunar.

- Sürüm: **0.5.1** (`Cargo.toml`)
- Lisans: GPL-3.0-or-later (`LICENSE`)
- Platform: Linux (X11 veya Wayland)
- Arayüz dili: Türkçe / İngilizce (uygulama içinden değiştirilebilir)

## Özellikler

- **Özet**: sağlık puanı, sistem özeti, öneriler, trend grafiği.
- **Paketler**: pacman / apt / dnf / zypper otomatik tespiti, yüklü paket listesi,
  arama, bağımlılık sorgusu (`why depends`), kaldırma önizlemesi (pacman), toplu
  kaldırma/temizleme ve otomatik kaldırma.
- **Temizleme**: 14 bakım hedefi (kullanıcı ve sistem önbellekleri, journal, paket
  önbellekleri, shader önbellekleri, `/tmp` vb.); korumalı dizinler atlanır, sembolik
  bağlantılar takip edilmez, boyut hesabı `lstat` kullanır.
- **Başlangıç**: XDG autostart ve systemd kullanıcı servisleri; açma/kapama, kullanıcı
  override dosyası (`Hidden=true`) desteği.
- **Performans**: anlık CPU/bellek/disk/ağ/GPU ölçümleri, süreç listesi, FPS log
  karşılaştırma.
- **Oyun Modu**: rekabetçi FPS önerileri, CPU governor/EPP/güç profili, swappiness/THP/
  max_map_count, TCP BBR + fq, AMD GPU seviyesi, AMD X3D, KWin tearing/latency, scx
  scheduler, servis yönetimi, profil ve snapshot işlemleri (kısmi geri yükleme, son
  işlemi geri alma, önce/sonra farkı). **Sistem Analizi** alt sekmesi `oyunmodu`
  0. aşama keşif raporunu (topoloji, SMT/P-E/X3D, GPU/IRQ, cgroup v2, sched_ext,
  GameMode/MangoHud, CPU-GPU darboğaz ölçüm planı) salt okunur olarak gösterir.
- **Oyunlar**: 10 küratörlü oyun profili (`assets/games.json` olarak gömülü), Steam
  kütüphanesi taraması, oyun bazlı tweak/grafik ayarları, shader önbelleği analizi,
  başlatma seçenekleri oluşturucu ve doğrulayıcı.
- **Geçmiş**: işlem günlüğü (`history.jsonl`).
- **Rapor / Doctor**: sistem sağlık denetimi (insan okunur ve JSON çıktısı), güncelleme
  denetimi, uygulama günlüğü.
- **Ek**: hızlı arama (`Ctrl+K`), dil seçimi, otomatik güncelleme denetimi (varsayılan
  kapalı, isteğe bağlı), başlangıçta otomatik başlatma anahtarı, hakkında penceresi.

## Gereksinimler

- Linux, `libxkbcommon`, X11/XCB veya Wayland kütüphaneleri, OpenGL (glow)
- Derleme için Rust stable (`cargo`, `rustc`) + `pkg-config`, C derleyicisi
- Ayrıcalıklı işlemler için `pkexec` (polkit) ve `/usr/bin/python3`
  (`assets/privhelper.py` yardımcısı Python standart kütüphanesiyle çalışır)
- İsteğe bağlı: `gamemode`, `mangohud`, `gamescope`, `scx-scheds`, `ananicy-cpp`

## Hızlı Başlangıç

```bash
# Kaynak ağacından çalıştır (release derler)
./run.sh

# veya doğrudan
cargo run --release
```

Derleme çıktıları: `target/release/abrek-optimizer` (GUI/CLI) ve
`target/release/oyunmodu` (oyun performansı CLI'si).

## Kurulum

```bash
./install.sh                     # kullanıcı kurulumu (~/.local) + ayrıcalıklı yardımcı
./install.sh --system            # /usr/local altına sistem kurulumu (sudo/root)
./install.sh --skip-system       # yalnız kullanıcı dosyaları (yardımcı/paket kurmadan)
./install.sh --gaming-tools      # oyun araçlarını da kur
./install.sh --yes               # etkileşimsiz
./install.sh --system-only       # derleme bağımlılıkları + ayrıcalıklı yardımcı
./install.sh --install-helper    # yalnız ayrıcalıklı yardımcıyı kur
./install.sh --remove-helper     # yalnız ayrıcalıklı yardımcıyı kaldır
./install.sh --skip-helper       # yardımcıyı kurma
./install.sh --check-missing     # eksik paketler + yardımcı durumunu listele
./install.sh --uninstall         # kurulumu kaldır
./install.sh --help
```

Kurulum davranışı:

- Kaynak ağacında çalıştırılırsa `cargo build --release` ile derlenir; yanında hazır
  `abrek-optimizer` ve `oyunmodu` ikilileri bulunan dağıtım paketinde (`Cargo.toml`
  yoksa) hazır ikililer derlenmeden kurulur.
- Kullanıcı kurulumu: `~/.local/bin/abrek-optimizer` + `~/.local/bin/oyunmodu`,
  `~/.local/share/applications/AbrekOptimizer.desktop`,
  `~/.local/share/icons/hicolor/scalable/apps/abrekoptimizer.svg`.
- `--uninstall` her iki komutu da kaldırır.
- Sistem kurulumu: `/usr/local/bin`, `/usr/local/share/applications`,
  `/usr/local/share/icons/hicolor/scalable/apps` (root sahipli).
- Ayrıcalıklı yardımcı: `/usr/local/lib/abrek-optimizer/privhelper.py` (root, `0755`).
- Eski `/etc/sudoers.d/90-abrek-optimizer` NOPASSWD kuralı bulunursa kaldırılır.
- `install-gui.sh`, terminal yoksa kendini bir terminalde yeniden başlatıp `install.sh --user`
  çalıştıran grafik kurulum başlatıcısıdır.

## CLI Kullanımı

```bash
abrek-optimizer                         # Grafik arayüzü başlat
abrek-optimizer --doctor [--json]       # Sistem sağlık denetimi (JSON makine okunur)
abrek-optimizer --version               # Sürüm bilgisi
abrek-optimizer --check-update          # GitHub Releases güncelleme denetimi
abrek-optimizer --recover               # Yarım kalan oyun oturumu ayarlarını geri yükle
abrek-optimizer --game <appid> <komut>  # Steam oyun sarmalayıcısı (%command% yerine)
abrek-optimizer --help
```

Örnek Steam başlatma seçenekleri:

```text
abrek-optimizer --game 730 %command%
```

`--game` sarmalayıcısı oyun öncesi snapshot alır, oyuna özel tweak/profili uygular,
oyun bittikten sonra ayarları geri yükler; yarıda kesilen oturumlar `--recover` ile
temizlenir.

## Oyunmodu CLI (0. aşama: keşif)

`oyunmodu`, ölçüm tabanlı oyun performansı yardımcısıdır. Hiçbir kazancı ölçmeden
iddia etmez; bir ayarı değiştirmeden önce eski değeri kaydeder ve değişikliği geri
alınabilir yapar. Bu sürümde yalnızca **0. aşama (keşif)** hazırdır:

```bash
oyunmodu kesif            # İnsan okunur sistem raporu (salt okunur)
oyunmodu kesif --json     # Makine okunur JSON raporu (stage: 0, readonly: true)
oyunmodu --help
```

Rapor içeriği:

- CPU topolojisi: mantıksal/fiziksel çekirdek, paket, SMT, hibrit P/E (`cpu_capacity`),
  AMD X3D arayüzü, L3 önbellek paylaşımı (`/sys` üzerinden; sabit CPU numarası yok).
- PCI GPU'lar (satıcı/sürücü/IRQ), sanal GPU uyarısı ve `/proc/interrupts` kategori
  özeti (GPU/USB/ses/depolama/ağ/zamanlayıcı) + paylaşılan IRQ hatları.
- cgroup v2 + `cpuset`, `sched_ext` durumu ve kurulu `scx_*` araçları, `irqbalance`,
  GameMode/MangoHud/Gamescope, Steam dizinleri ve araç envanteri.
- Bulgular ve **CPU vs GPU darboğaz ölçüm planı** (aynı sahnede dönüşümlü en az 7
  MangoHud CSV kaydı, %1/%0,1 low, çözünürlük düşürme ayrım testi, PSI/thread/IRQ kanıtı).

Keşif komutu hiçbir dosyayı yazmaz, servis/ayar değiştirmez; yalnızca `/sys`, `/proc`,
`/etc/os-release` okur ve `systemctl show` (salt okunur) ile araç konumlarını sorgular.
GUI'de aynı rapor **Oyun Modu → Sistem Analizi** alt sekmesinde görüntülenir.

## Ayrıcalıklı İşlem Modeli (privhelper)

UI, root gerektiren komutları doğrudan `sudo` ile çalıştırmaz. `src/core/privops.rs`
komutları yanlarında yapılandırılmış `ops` listesiyle taşır ve `pkexec` üzerinden
`/usr/local/lib/abrek-optimizer/privhelper.py` yardımcısını çağırır:

- İstek JSON olarak stdin'den verilir; tüm işlemler çalıştırılmadan önce doğrulanır
  (fail-closed).
- Yardımcı kabuk kullanmaz; işlemler beyaz liste üzerinden argv ile yürütülür.
- Yardımcının kendisi ve üst dizinleri root sahiplidir, grup/diğer yazma izni yoktur,
  sembolik bağlantı değildir; `install.sh` ve `privops::find_helper` bunu doğrular.
- `ABREK_PRIVHELPER` ortam değişkeni yalnızca geliştirme/test amacıyla özel bir yardımcı
  yolu belirtmek için kullanılabilir (root sahiplik doğrulaması bu yolda yapılmaz).

Yardımcı bulunamazsa veya `pkexec` yoksa ayrıcalıklı işlemler hata mesajıyla durur;
`install.sh --install-helper` (veya `--system-only`) ile kurulabilir.

## Veri Dizinleri ve Ortam Değişkenleri

| Amaç | Varsayılan | Geçersiz kılma |
| --- | --- | --- |
| Durum (`abrek.log`, `history.jsonl`, `trend.jsonl`, snapshot'lar, bekleyen oturum) | `~/.local/state/abrek` | `ABREK_STATE_DIR` veya `XDG_STATE_HOME` |
| Yapılandırma (`profiles.json`, `settings.json`) | `~/.config/abrek` | `ABREK_CONFIG_DIR` veya `XDG_CONFIG_HOME` |
| Özel ayrıcalıklı yardımcı yolu | — | `ABREK_PRIVHELPER` |
| Ev dizini | `$HOME` | `HOME` |

Tüm yollar `src/core/paths.rs` üzerinden **çağrı anında** okunur; böylece testler
ortam değişkenleriyle izole edilebilir.

## Modül Haritası (Python → Rust)

| Python (`abrekoptimizer/`) | Rust (`src/`) |
| --- | --- |
| `__main__.py` | `main.rs`, `lib.rs` |
| `i18n.py` | `i18n.rs` |
| `core/paths` (yeni) | `core/paths.rs` |
| `core/applog.py` | `core/applog.rs` |
| `core/autostart.py` | `core/autostart.rs` |
| `core/cleaner.py` | `core/cleaner.rs` |
| `core/doctor.py` | `core/doctor.rs` |
| `core/fpslog.py` | `core/fpslog.rs` |
| `core/gamewrap.py` | `core/gamewrap.rs` |
| `core/history.py` | `core/history.rs` |
| `core/iconres.py` | `core/iconres.rs` |
| `core/perfmon.py` | `core/perfmon.rs` |
| `core/pkgmanager.py` | `core/pkgmanager.rs` |
| `core/privops.py` | `core/privops.rs` |
| `core/profiles.py` | `core/profiles.rs` |
| `core/services.py` | `core/services.rs` |
| `core/snapshot.py` | `core/snapshot.rs` |
| `core/trend.py` | `core/trend.rs` |
| `core/update.py` | `core/update.rs` |
| `core/gameopt/*` | `core/gameopt/*` (models, helpers, detect, commands, recommendations) |
| `core/games/*` | `core/games/*` (models, library, cache, tweaks, launch) |
| `ui/*` | `ui/main_window.rs`, `ui/theme.rs` (egui) |
| — (yeni) | `oyunmodu/` (`topology`, `irq`, `discover`) + `bin/oyunmodu.rs` |
| `privhelper.py` | `assets/privhelper.py` (değiştirilmeden kopyalanır) |

## Testler ve CI

```bash
cargo test                    # birim testleri + uçtan uca CLI testleri
cargo clippy --all-targets -- -D warnings
cargo fmt --all -- --check
bash scripts/check.sh         # kabuk sözdizimi + fmt + clippy + test + CLI duman testi
```

- Birim testleri çekirdek modüllerin içindedir (`#[cfg(test)] mod tests`); ortam
  değiştiren testler `paths::TEST_ENV_LOCK` + `paths::EnvGuard` kullanır.
- `tests/cli.rs` derlenmiş ikilileri çalıştırarak `--version`, `--help`,
  `--doctor --json`, `--game` ve `oyunmodu kesif [--json]` doğrulamalarını sınar.
- `oyunmodu` birim testleri fikstür `/sys` + `/proc` ağaçlarıyla topoloji, IRQ ve keşif
  raporunu deterministik olarak sınar.
- GitHub Actions iş akışı (`.github/workflows/ci.yml`): fmt, clippy, test, release
  derlemesi ve CLI duman testleri.

## Tasarım Notları

- Orijinal Python kodu referans alınmıştır; çekirdek davranış ve veri dosyası biçimleri
  (JSON/JSONL) uyumludur.
- Arayüz PySide6 yerine egui ile yeniden yazılmıştır; aynı sekmeler ve işlem akışları
  korunmuştur. Görsel tasarımda sol gezinme çubuğu, kart tabanlı yerleşim, eşit boyutlu
  metrik kartları, durum etiketleri (pill) ve alt durum çubuğu kullanılır; renkler
  `ui/theme.rs` içinde merkezîdir. Gömülü yazı tiplerinde bulunmayan oklar/işaretler için
  sistemde varsa DejaVu/Noto Symbols yedek yazı tipleri yüklenir.
- `cleaner::is_protected`, Python `Path.resolve()` (strict=False) davranışını taklit
  ederek var olmayan yolları en yakın mevcut üst dizin üzerinden çözer; kırık sembolik
  bağlantılar hata üretmeden temizlenir.
- `gameopt` komut üreticileri kullanıcı girdisini argv/op alanlarında beyaz liste ile
  sanitize eder; shell metakarakterleri etkisizleştirilir.
- Apt `cascade` kaldırma komutunda paket adları shell betiğine gömülmez, argv olarak
  geçirilir ve ardından `autoremove --purge` çalıştırılır.
- Profil kaydı (`profiles::save_all`) geçici dosya + `rename` ile atomik yapılır.

## Lisans

Bu proje **GPL-3.0-or-later** lisansı altındadır. Ayrıntılar için `LICENSE` dosyasına
bakın.
