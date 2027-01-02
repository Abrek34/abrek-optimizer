# Abrek Optimizer (Rust)

Linux için **sistem temizleme + paket yönetimi + performans izleme + oyun başına profil**
aracının Rust portu. Orijinal Python/PySide6 **Abrek Optimizer v0.5.1** sürümünün çekirdek
davranışını ve sekme yapısını `eframe/egui` tabanlı Rust uygulaması ve ölçüm tabanlı
`oyunmodu` komut satırı aracıyla sunar.

- Sürüm: **0.6.2** (`Cargo.toml`)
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
- **Oyun Modu**: rekabetçi FPS önerileri (her öneri **Oturumluk** / **Kalıcı** / **Bilgi**
  kapsamıyla ve yeniden başlatma davranışıyla işaretlenir; oturumluk ve kalıcı öneriler
  ayrı düğmelerle uygulanır), CPU governor/EPP/güç profili, swappiness/THP/
  max_map_count, TCP BBR + fq, AMD GPU seviyesi, AMD X3D, KWin tearing/latency, scx
  scheduler, servis yönetimi, profil ve snapshot işlemleri (kısmi geri yükleme, son
  işlemi geri alma, önce/sonra farkı). `oyunmodu` alt sekmeleri: **Sistem Analizi**
  (0. aşama keşif raporu; topoloji, SMT/P-E/X3D, GPU/IRQ, cgroup v2, sched_ext,
  GameMode/MangoHud, CPU-GPU darboğaz ölçüm planı), **Kıyaslama** (1. aşama turları,
  koşu ekleme, doğrulamalı rapor, tek log analizi), **Gözlem** (4. aşama salt okunur
  örnekleme; süreli veya isteğe bağlı sarmalanan komutla canlı çıktı ve Durdur),
  **Oturumlar** (2. aşama kayıtları ve onaylı root geri alma), **CPU İzolasyonu**
  (5. aşama plan + geçici systemd kapsamı; canlı çıktı ve Durdur) ve
  **IRQ Yönlendirme** (6. aşama plan + onaylı root uygulaması; isteğe bağlı
  sarmalanan komutla otomatik geri alma). Sistem Analizi ve tek log analizi raporları
  metin/JSON olarak dışa aktarılabilir.
- **Oyunlar**: 10 küratörlü oyun profili (`assets/games.json` olarak gömülü), Steam
  kütüphanesi taraması, oyun bazlı tweak/grafik ayarları, shader önbelleği analizi,
  başlatma seçenekleri oluşturucu ve doğrulayıcı.
- **Arka plan işlemleri**: ana pencerede root gerektiren veya uzun süren işlemler
  (paket kaldırma, bağımlılık sorgusu, otomatik kaldırma, paket önbelleği, servis
  aç/kapat, güç profili, profil/tweak/öneri uygulama, temizlik, snapshot geri yükleme
  ve son işlemi geri alma) tek arka plan yuvasında çalışır; arayüz beklemez, alt
  çubukta etiket ve süre gösterilir, iş sürerken kapatma ertelenir.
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

## Oyunmodu CLI (0–6. aşamalar)

`oyunmodu`, ölçüm tabanlı oyun performansı yardımcısıdır. Hiçbir kazancı ölçmeden
iddia etmez; bir ayarı değiştirmeden önce eski değeri kaydeder ve değişikliği geri
alınabilir yapar. Hazır aşamalar (ürün planındaki numaralarla; ayrı bir 3. aşama
modülü yoktur):

- **0. aşama — keşif**: `kesif` salt okunur sistem raporu
- **1. aşama — kıyaslama**: `analiz`, `kiyasla` MangoHud CSV analizi ve turlu istatistik
- **2. aşama — oturum/geri alma/gözetmen**: `oturum`, `geri-al` ve sarmalanan komutlarda
  sinyalde otomatik geri alma
- **4. aşama — gözlem**: `olc` salt okunur CPU/PSI/bellek/IRQ/frekans/sıcaklık ölçümü
- **5. aşama — CPU izolasyonu**: `run` geçici kullanıcı systemd kapsamı (root yok)
- **6. aşama — IRQ yönlendirme**: `irq planla|uygula` geçici IRQ affinity ve geri alma

```bash
oyunmodu kesif            # İnsan okunur sistem raporu (salt okunur)
oyunmodu kesif --json     # Makine okunur JSON raporu (stage: 0, readonly: true)
oyunmodu analiz log.csv   # Tek MangoHud CSV'sinin istatistikleri (salt okunur)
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

### 1. aşama: MangoHud CSV analizi ve turlu kıyaslama

Tek bir log için:

```bash
oyunmodu analiz ~/MangoHud/game.csv
oyunmodu analiz game.csv --isinma 15 --log-araligi-ms 0 --json
```

- CSV başlığı korunur (`;`/sekme/virgül ayırıcıları ve tırnaklı ondalık virgül desteklenir);
  `fps` zorunlu, `frametime` yoksa veya bozuksa **sessizce geçilmez**, uyarıyla
  `1000/fps`'ten türetilir (`frametime_derived: true`).
- `--log-araligi-ms 0` kare modu (her satır bir kare; ağırlık 1), `>0` zaman modu
  (ağırlık `elapsed` farkı) olarak hesaplanır. `--isinma` için `elapsed` sütunu gerekir.
- Ortalama FPS ağırlıklı ortalama frametime'dan (`1000/ort. ft`) hesaplanır; p50/p95/p99
  frametime, %1 ve %0,1 low (en yavaş kuyruk) ile ağırlıklı CPU/GPU yükü raporlanır.
  Geçersiz satırlar, ısınmada atılanlar ve eksik sütunlar uyarı olarak listelenir.
- %0,1 low yalnızca bilgi amaçlıdır; nihai karar ortalama FPS ve %1 low'a dayanır.

Turlu kıyaslama her iki faz için de ham logları ve meta veriyi arşivler
(`$ABREK_STATE_DIR/oyunmodu/rounds/<tur>/`), yeniden ayrıştırır ve SHA-256 ile
bütünlüğü doğrular:

```bash
# 1) Turu başlat (meta veri sabitlenir; ayarların SHA-256'sı hesaplanır)
oyunmodu kiyasla baslat --ad cs2-ayar-a --oyun cs2 --appid 730 \
  --sahne "awp_map bot maçı" --ayarlar "rekabetçi 1920x1080, fps_max 0" \
  --cozunurluk 1920x1080 --surum surucu=ornek-gpu --log-araligi-ms 0 \
  --log-suresi-s 60 --isinma 15 --esik 1.0

# 2) En az 7 baseline + 7 candidate koşusunu DÖNÜŞÜMLÜ sırayla ekle
for i in $(seq 1 7); do
  oyunmodu kiyasla ekle --tur cs2-ayar-a --faz baseline  --log logs/b$i.csv
  oyunmodu kiyasla ekle --tur cs2-ayar-a --faz candidate --log logs/c$i.csv
done

# 3) Ön rapor (tek tur; nihai iddia için doğrulama gerekli uyarısı verir)
oyunmodu kiyasla rapor --tur cs2-ayar-a

# 4) Aynı alanlarla AYRI bir doğrulama turu başlat (--ad cs2-ayar-a-dogrulama),
#    baseline + candidate koşularını yeniden ölçüp 7+7 dönüşümlü ekle,
#    ardından nihai raporu üret:
oyunmodu kiyasla rapor --tur cs2-ayar-a --dogrulama cs2-ayar-a-dogrulama
oyunmodu kiyasla rapor --tur cs2-ayar-a --dogrulama cs2-ayar-a-dogrulama --json
oyunmodu kiyasla listele
```

İstatistik kuralları:

- **En az 7 geçerli koşu/faz** ve dönüşümlü sıra (en fazla 2 ardışık aynı faz) zorunludur;
  eksikse veya sıra bozuksa tur `yetersiz veri` olur.
- Geçersiz/bozuk/özeti uyuşmayan koşular **sebebiyle birlikte dışlanır** ve raporda
  gösterilir; sessizce tahrif edilmiş log kullanılmaz.
- Fark için %95 güven aralığı, baseline koşularının deterministik bootstrap'i (10.000
  yeniden örnekleme) ile hesaplanır; MDE baseline CV'sinden türetilir
  (`2.801585 × CV% × sqrt(2/n)`). Karar için GA sıfırı dışlamalı **ve** etki
  `max(ilan edilen eşik, MDE)` üstünde olmalıdır.
- **Kazanç** ancak ortalama FPS ve %1 low birlikte güvenilir kazanç gösterirse;
  birincil metriklerden biri güvenilir gerileme gösterirse sonuç **gerileme**dir.
- Tek turdaki kazanç/gerileme nihai değildir: doğrulama turu aynı oyun/appid/sahne/
  ayar hash'i/çözünürlük/log aralığı/ısınma/eşik/sürümlerle uyumlu olmalı ve aynı yönü
  göstermelidir. Aksi halde sonuç `belirsiz / doğrulanamadı` (veya `yetersiz veri`) olur.
- Hiçbir sistem ayarı değiştirilmez; yalnızca durum dizinine arşiv yazılır. Yüzdeler
  ölçülen sahne ve ayarlara özeldir; başka oyuna/sisteme genellenemez.

MangoHud'u `log_interval` (0 = kare modu, >0 = ms zaman aralığı) ve istenirse
`log_duration` ile çalıştırıp oluşan CSV'yi `ekle --log` ile verin. Aynı dosyayı
iki faza da eklemeyin; `ekle` sırayı otomatik numaralandırır.

### 2. aşama: oturum kaydı, geri alma ve gözetmen (watchdog)

Geçici bir değişiklik uygulanmadan **önce** eski değerler `$ABREK_STATE_DIR/oyunmodu/sessions/<kimlik>.json`
dosyasına atomik olarak kaydedilir (durum: `active`, `restored`, `failed`). Oturumlar
salt okunur komutlarla incelenir:

```bash
oyunmodu oturum listele [--json]              # Kayıtlı oturumlar ve etkin durumları
oyunmodu oturum goster --oturum <kimlik> [--json]
oyunmodu geri-al --oturum <kimlik>            # YALNIZCA PLAN: eski değerleri ve uyarıları göster
oyunmodu geri-al --oturum <kimlik> --uygula   # Root geri almayı privhelper ile uygula
```

- **Sahipsiz/çökük oturum (`stale`)**: `active` görünen bir oturumun sahibi PID artık
  yaşamıyorsa (çökme veya `SIGKILL`) etkin durum `sahipsiz/çökük (geri alma bekliyor)`
  olarak raporlanır; `geri-al` planı sahibi hâlâ yaşayan oturumlar için de uyarı verir.
  `restored`/`failed` oturumlar için `--uygula` bile root çağırmadan reddedilir.
- **Gözetmen**: `irq uygula --uygula -- <komut>` gibi sarmalanan komutlarda gözetmen
  ana iş parçacığında `SIGINT`/`SIGTERM`/`SIGHUP` sinyallerini engeller; ayrı bir iş
  parçacığı `sigtimedwait` ile sinyali yakalar, çocuk sürece iletir, geri almayı **tam
  bir kez** (`RestoreOnce`) çalıştırır ve sinyali varsayılan davranışla yeniden yükseltir.
  Normal çıkış ve hata durumlarında da geri alma çalışır. `SIGKILL` yakalanamaz; bu
  durumda oturum `active` kalır, sahibi ölü olduğu için `stale` görünür ve
  `oyunmodu geri-al --oturum <kimlik> --uygula` ile elle geri alınır.
- Değişiklikler kalıcı değildir; oturum dosyası yalnızca kayıt ve geri alma içindir.

### 4. aşama: salt okunur gözlem (`olc`)

```bash
oyunmodu olc --sure 10                              # 10 saniyelik metin raporu
oyunmodu olc --json --aralik-ms 250 --sure 5        # JSON raporu
oyunmodu olc --kaydet --etiket cs2-oturum --sure 30 # Ayrıca arşivle
oyunmodu olc --json -- ./oyun.sh                    # Komutu gözlemle, çıkış kodunu koru
```

- `/proc/stat`, `/proc/pressure/*` (PSI), `/proc/meminfo`, `/proc/loadavg`,
  `/proc/interrupts` ve varsa `/sys` cpufreq/sıcaklık kaynaklarından **salt okunur**
  örnekler alır; CPU meşguliyeti, iowait/steal, PSI duraklama oranları, ağırlıklı
  örnek ortalamaları ve IRQ hızları raporlanır. Eksik kaynaklar (`—`) olarak gösterilir.
- Komut verildiğinde `--sure` ile birlikte kullanılamaz; ölçüm komut bitince biter ve
  komutun çıkış kodu `oyunmodu`'nun çıkış kodu olur. `--json` ile komutun stdout'u
  stderr'e yönlendirilir; böylece stdout yalnızca geçerli JSON kalır.
- Yalnızca `--kaydet` verildiğinde rapor `$ABREK_STATE_DIR/oyunmodu/monitor/` altına
  JSON olarak arşivlenir. Rapor tek başına performans kazancı kanıtı değildir;
  kıyaslama için `kiyasla` kullanılır.

### 5. aşama: geçici CPU izolasyonu (`run`)

```bash
oyunmodu run --plan --json -- ./oyun            # Yalnızca plan (komut çalışmaz)
oyunmodu run -- ./oyun                          # Otomatik CPU seçimiyle çalıştır
oyunmodu run --cpular 0-3 -- ./oyun             # Açık oyun CPU listesiyle çalıştır
```

- Komut **normal kullanıcı** olarak geçici `systemd-run --user --scope --quiet --collect
  --unit=... -p AllowedCPUs=<liste> -- <komut>` kapsamında çalışır; root işlemi yoktur,
  kalıcı birim/ayar yazılmaz ve kapsam çıkışta otomatik kaldırılır. Çıkış kodu korunur.
- Otomatik seçim `/sys` topolojisinden yapılır: hibrit CPU'da P çekirdekleri, homojen
  CPU'da fiziksel çekirdeklerin yarısı oyuna ayrılır; SMT kardeşleri birlikte tutulur.
  Açık listede kardeşler ayrılırsa plan uyarı verir. Ev sahibi CPU'lar not olarak gösterilir.
- cgroup v2 + `cpuset` denetleyicisi, `systemd-run` ve systemd ≥ 252 yoksa plan
  `applicable: false` olur ve komut çalıştırılmaz. `--json` yalnızca `--plan` ile
  kullanılabilir; çalışan komutun stdout'u `oyunmodu`'ya aittir (plan stderr'e yazılır).

### 6. aşama: IRQ CPU yönlendirme (`irq planla|uygula`)

```bash
oyunmodu irq planla --cpular 8-11               # GPU IRQ'ları için salt okunur plan
oyunmodu irq planla --cpular 8-11 --hat 16 --json
oyunmodu irq uygula --cpular 8-11 --uygula      # Geçici uygula (oturum açar; elle geri al)
oyunmodu irq uygula --cpular 8-11 --uygula -- ./oyun  # Komut boyunca uygula, otomatik geri al
```

- `planla` salt okunur: `/proc/interrupts`, `/proc/irq/<N>/smp_affinity_list` ve `/sys`
  okunur. Varsayılan seçim `--gpu` (GPU IRQ hatları); `--hat <IRQ>` birden çok kez
  verilebilir ve `--gpu` ile birlikte kullanılamaz. Paylaşımlı IRQ hatları varsayılan
  olarak atlanır; `--paylasimli` ile plana dahil edilir. Yalnızca ilk hattın değil,
  tüm seçili hatların eski/yeni CPU listeleri planda görünür.
- `uygula` `--uygula` olmadan yalnızca planı gösterir (root çağrısı yok). `--uygula` ile
  önce oturum kaydedilir, sonra hatlar privhelper'ın `irq_affinity` işlemiyle yazılır;
  uygulama kısmen başarısız olursa otomatik geri alınır. Sarmalanan komut varsa
  gözetmen altında çalışır ve çıkışta/sinyalde oturum geri alınır; komut yoksa oturum
  sahipsiz `active` kalır ve `geri-al --oturum <kimlik> --uygula` bekler.
- IRQ affinity değişiklikleri **yeniden başlatmada kaybolur**; hiçbir kalıcı yapılandırma
  dosyası yazılmaz. Paylaşımlı hatlarda diğer aygıtlar da etkilenebileceği için kazanç
  ölçülmeden iddia edilmez.

### GUI panelleri (Oyun Modu alt sekmeleri)

Aynı çekirdek API'ler `src/ui/oyunmodu_panels.rs` içindeki egui panelleriyle de
kullanılabilir:

- **Öneriler**: her öneri renkli kapsam rozetiyle (`Oturumluk`, `Kalıcı`, `Bilgi`)
  gösterilir ve açıklamasında yeniden başlatmada sıfırlanıp korunacağı yazılıdır.
  `Oturumluk önerileri uygula` yalnızca bu oturumda geçerli ayarları (governor, EPP,
  X3D, NVIDIA PowerMizer, AMD GPU seviyesi, THP), `Kalıcı önerileri uygula` ise
  yapılandırmaya yazılan ayarları (PPD profili/servisi, scx, BBR, swappiness,
  max_map_count, ananicy servisi, KWin, zram, PipeWire RT, oyun araçları) uygular;
  komutu olan her karttaki `Bu öneriyi uygula` düğmesi yalnızca o öneriyi uygular. Uygulama
  öncesi otomatik snapshot zorunludur; snapshot alınamazsa hiçbir komut çalışmaz.
  Özet sekmesi oturumluk/kalıcı/bilgi sayılarını gösterir. Sekmelerdeki hızlı sistem
  ayarı düğmeleri (governor, EPP, güç profili, swappiness, THP, BBR, max_map_count,
  AMD GPU, scx, KWin, zram, PipeWire RT gibi) da aynı snapshot zorunlu akıştan geçer;
  başarısızlıkta otomatik geri alınır. NVIDIA PowerMizer, paket kurulumu ve shader
  cache ortamı dosyası kullanıcı komutu olarak doğrudan çalışır.
- **Sistem Analizi**: 0. aşama keşif raporunu gösterir; `JSON görünümü` kutusu ve
  `Raporu dışa aktar...` düğmesiyle metin veya JSON olarak kaydedilebilir (önerilen ad
  `sistem-analizi.<uzantı>`).
- **Kıyaslama**: turları listeler, yeni tur başlatır, temel/aday koşusu ekler, ön veya
  doğrulama raporunu üretir (metin/JSON, nihai karar ve gerekçeler) ve tek log analizi
  yapar. Tek log analizinde `JSON görünümü` ve `Raporu dışa aktar...` (önerilen ad
  `<log>-analiz.<uzantı>`) bulunur. MangoHud CSV yolu için `Gözat...` dosya seçici
  (CSV filtresi, dizin gezinme, gizli dosyaları gösterme) ve raporda olduğu gibi
  dosya seçicide de JSON/metin dışa aktarma (atomik yazma, var olan dosya için açık
  üzerine yazma onayı) vardır. Açma kipinde listeden tıklamanın yanı sıra
  `Dosya adı veya yolu:` alanına göreli ad, mutlak yol veya `~/` ile başlayan yol
  yazılıp `Seç`/Enter ile de dosya açılabilir; dizin yazılırsa o dizine girilir.
  Tur/rapor/analiz işleri arka plan iş parçacığındadır; arayüz bloklanmaz.
- **Gözlem**: aralık, süre, etiket ve arşivleme seçenekleriyle salt okunur örnekleme;
  isteğe bağlı **gözlemlenecek komut** alanı doldurulursa süre yok sayılır, komut
  yakalanan stdout/stderr çıktısıyla çalıştırılır ve örnekleme komut bitene kadar
  sürer. Komut çıktısı canlı gösterilir, `Durdur` süreç grubunu sonlandırır (SIGTERM,
  2 saniye içinde sonlanmazsa SIGKILL) ve çıkış kodu rapora yazılır. İlerleme sayacı,
  metin/JSON rapor görünümü ve `Raporu dışa aktar...` düğmesi vardır.
- **Oturumlar**: oturum listesi/ayrıntısı, etkin durum ve değişiklikler; root geri alma
  yalnızca onay kutusu işaretlenip `privops` çağrıldıktan sonra yapılır (geçmişe
  yazılır). Geri alma arka plan iş parçacığında çalışır; `pkexec` onayı sırasında
  arayüz yanıt vermeye devam eder ve ilerleme göstergesi gösterilir.
- **CPU İzolasyonu**: CPU listesi ve komut satırı (tırnak/kaçış desteği, kabuk yok) ile
  plan oluşturur; uygulanabilirse komutu geçici `systemd-run --user --scope` kapsamında
  arka planda çalıştırır, stdout/stderr çıktısını canlı gösterir ve çıkış kodunu yazar.
  `Durdur` komut grubunu sonlandırır; kapsam komut bitince kalkar.
- **IRQ Yönlendirme**: GPU veya belirli IRQ seçimiyle salt okunur plan; uygulama kartı
  root uyarısını, hedef/seçili hat özetini ve geri alma komutunu gösterir. Uygulama
  yalnızca onay kutusuyla ve arka plan iş parçacığında yapılır; oturum kaydedilir ve
  `irq_affinity` işlemleri yazılır. İsteğe bağlı **sarmalanacak komut** verilirse
  değişiklikler komut boyunca etkin kalır; komut normal çıkışta, başlatma hatasında veya
  `Durdur ve geri al` ile otomatik geri alınır, komut çıktısı canlı gösterilir. Komut
  boş bırakılırsa değişiklikler Oturumlar sekmesinden geri alınana kadar etkin kalır.
- **Kapatma koruması**: root işlemi, oturum geri alma veya sarmalanan komut sürerken
  pencere kapatma isteği ertelenir; çalışan komutlara durma isteği gönderilir ve
  otomatik geri alma tamamlanınca pencere kapatılabilir.
- **Süreç dışı oturum gözetmeni**: GUI açılışta `--session-watchdog <pid>` gizli
  kipiyle kendisini izleyen ayrı oturumlu bir yardımcı süreç başlatır. GUI `SIGKILL`
  ile öldürülür veya çökerse bu gözetmen sahipsiz (`stale`) IRQ oturumlarını kayıtlı
  eski değerlerine geri almaya çalışır (`privops`; root onayı istenebilir). Geri alma
  başarısız olursa oturum etkin kalır ve hata notu düşülür; Oturumlar sekmesinden veya
  `oyunmodu geri-al --oturum <kimlik> --uygula` ile elle tekrar denenebilir. Komut
  sarmalamadan elle açılan (PID'siz) oturumlara gözetmen dokunmaz.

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
- **IRQ geri alma işlemi (`irq_affinity`)**: `oyunmodu` oturumlarının eski IRQ CPU
  listelerini geri yazmak için eklenen işlemdir. IRQ numarası 1–65535 aralığında
  olmalı, CPU listesi kanonik biçimde (`0-3,8` gibi; boşluksuz, artan aralıklar, en fazla
  128 karakter / 4096 aralık / 8192 CPU) verilmeli ve yalnızca `/sys/devices/system/cpu/online`
  içindeki çevrimiçi CPU'ları içermelidir. Hedef `/proc/irq/<N>/smp_affinity_list`
  sembolik bağlantı değilse ve mevcutsa yazılır; dosya yoksa veya doğrulama başarısızsa
  işlem reddedilir. Tüm istekler yine çalıştırılmadan önce toplu doğrulanır (fail-closed).
- **Yapılandırma yazımı ve geri alma (`config_restore`, `scx_set`, `scx_restart`,
  `scx_stop`, `sysctl`, `sysctl_restore_files`, `zram_setup`, `pipewire_rt`)**: yönetilen
  dosyalar (`/etc/scx_loader.toml`, `/etc/systemd/zram-generator.conf`,
  `/etc/security/limits.d/95-pipewire-rt.conf`, Abrek sysctl dosyaları) aynı dizinde
  geçici dosya + `fsync` + atomik `rename` ile yazılır; sembolik bağlantı hedefleri
  reddedilir, okuma hatası dosya yokluğu sayılmaz. İlk değişiklikten önce önceki
  içerik/yokluk durumu `/var/lib/abrek-optimizer/config-backups/<id>.json` altına
  yedeklenir; snapshot yönetilen dosyaların içeriğini ve var/yok durumunu birebir
  kaydeder ve geri yükler. `scx_set` öncesi çekirdek `sched_ext` desteği ve scheduler
  ikilisi doğrulanır; servis başlatma/doğrulama başarısız olursa önceki yapılandırma ve
  servis etkin/aktif durumu geri getirilir. Snapshot ayrıca `scx_loader.service`
  etkinlik durumunu kaydeder; geri yükleme önceden devre dışı olan servisi
  etkinleştirmez. zram ve PipeWire geri yüklemesi yapılandırma dosyasını birebir geri
  yazar; çalışan zram aygıtı bir sonraki yeniden başlatmada eski yapılandırmayla
  oluşur, kullanıcının `audio` grup üyeliği geri alınmaz (ses erişimini bozmamak için).
- **Zaman aşımı ve kurtarma kaydı**: ayrıcalıklı komutlar kendi süreç grubunda başlatılır;
  zaman aşımında/hatada tüm grup `SIGKILL` ile sonlandırılır, okuyucu iş parçacıkları
  birleştirilir ve sonuç kodu 124 döner. Oyun sarmalayıcısının bekleyen oturum kaydı
  (`pending-game-session.json`) atomik yazılır; yazılamazsa ayarlar uygulanmadan oyun
  başlatılır. Bozuk/okunamayan kayıt veya snapshot'ı bulunamayan kayıt silinmez,
  `failed` olarak korunur ve kullanıcıya bildirilir.
- **`/tmp` temizliği (`clean_tmp`)**: `find` sıfırdan farklı kodla dönerse kısmi temizlik
  hatası bildirilir; sessiz başarı varsayılmaz.

Yardımcı bulunamazsa veya `pkexec` yoksa ayrıcalıklı işlemler hata mesajıyla durur;
`install.sh --install-helper` (veya `--system-only`) ile kurulabilir.

## Veri Dizinleri ve Ortam Değişkenleri

| Amaç | Varsayılan | Geçersiz kılma |
| --- | --- | --- |
| Durum (`abrek.log`, `history.jsonl`, `trend.jsonl`, snapshot'lar, bekleyen oturum, `oyunmodu/rounds/`, `oyunmodu/monitor/`, `oyunmodu/sessions/` arşivleri) | `~/.local/state/abrek` | `ABREK_STATE_DIR` veya `XDG_STATE_HOME` |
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
| `ui/*` | `ui/main_window.rs`, `ui/theme.rs`, `ui/oyunmodu_panels.rs`, `ui/file_dialog.rs`, `ui/bg.rs`, `ui/bg_ops.rs` (egui) |
| — (yeni) | `oyunmodu/` (`topology`, `irq`, `discover`, `bench`, `session`, `watchdog`, `supervisor`, `monitor`, `isolate`, `irqroute`) + `bin/oyunmodu.rs` |
| `privhelper.py` | `assets/privhelper.py` (Rust portu; `irq_affinity`, `config_restore`, `scx_restart`/`scx_stop` ve atomik/yedekli yapılandırma yazımı eklendi) |

## Testler ve CI

```bash
cargo test                    # birim testleri + uçtan uca CLI testleri + gözetmen sinyal testi
cargo clippy --all-targets -- -D warnings
cargo fmt --all -- --check
bash scripts/check.sh         # kabuk sözdizimi + fmt + clippy + test + Python testleri + CLI duman testi
```

- Birim testleri çekirdek modüllerin içindedir (`#[cfg(test)] mod tests`); ortam
  değiştiren testler `paths::TEST_ENV_LOCK` + `paths::EnvGuard` kullanır.
- `tests/cli.rs` derlenmiş ikilileri çalıştırarak `--version`, `--help`,
  `--doctor --json`, `--game`, `oyunmodu kesif [--json]`, `oyunmodu analiz`,
  `oyunmodu kiyasla` (arşiv + rapor + doğrulama uyarısı), `oyunmodu oturum`/`geri-al`
  (boş liste, fikstür oturumlar, sahipsiz/etkin durum, salt okunur plan, geçersiz kimlik),
  `oyunmodu olc` (JSON/metin, arşiv, komut çıkış kodu ve stdout yönlendirmesi),
  `oyunmodu run --plan` (JSON/metin, otomatik/açık CPU, geçersiz CPU) ve
  `oyunmodu irq planla|uygula` (plan, seçim/çelişki doğrulaması) doğrulamalarını sınar.
- `oyunmodu` birim testleri fikstür `/sys` + `/proc` ağaçlarıyla topoloji, IRQ ve keşif
  raporunu; `bench` testleri SHA-256 vektörleri, kare/zaman modu ayrıştırma, ısınma,
  geçersiz satır/eksik frametime uyarıları, bootstrap GA/MDE kararı, sıra ihlali,
  tahrif edilmiş log dışlama ve doğrulama turu akışını; `session`/`irqroute` testleri
  oturum kaydı, sahipsiz tespiti, geri alma/geri yükleme kuyruğu, IRQ seçimi, paylaşımlı
  hat atlama, uygulama hatasında otomatik geri alma ve geri alma yürütücüsünü;
  `watchdog` testleri `RestoreOnce` tekilliğini ve korumalı komut akışını;
  `supervisor` testleri sahipsiz oturumların seçilip geri alınmasını, etkin/elle
  oturumlara dokunulmamasını ve başarısız geri almanın oturumu etkin bırakıp tekrar
  denenebilmesini; ayrıca
  `tests/watchdog_signal.rs` (`harness = false`, tek iş parçacıklı yardımcı süreçle)
  `SIGTERM`/`SIGINT`/`SIGHUP` sinyallerinde çocuğun sonlandığını, geri almanın tam bir
  kez çalıştığını ve sarmalayıcının sinyalle/`128+sinyal` ile çıktığını doğrular;
  `monitor`
  testleri örnek/özet/arşiv biçimini; `procrun` testleri stdout/stderr yakalama, çıkış
  kodu, süreç grubu iptali (SIGTERM/SIGKILL), önceden iptal ve sessiz komutta düzenli
  tick çağrısını; GUI panel testleri gerçek pencere açmadan egui `Context` ile beş
  paneli çizmeyi, fikstür oturumu listeleme ve gözlem arşivini, sahte runner ile arka
  plan oturum geri almayı, sarmalanmış gözlem komutunun çıktı/çıkış kodunu, izolasyon
  canlı çıktısı ve `Durdur` ile süreç grubu sonlandırmayı, sarmalanmış IRQ komutunun
  normal çıkışta ve iptalde otomatik geri alınmasını, kapatma korumasını ve dosya
  penceresinin başsız çizimini, Sistem Analizi ve tek log analizi dışa aktarma
  pencerelerini doğrular; `main_window` testleri `BgOutcome` uygulamasını, yanlış boyut
  listesinin yok sayılmasını, tek arka plan yuvasının ikinci işi reddetmesini ve
  tamamlanan işin sonucunun uygulanmasını; `bg`/`bg_ops` testleri tek kanal/yuvayı,
  adım yürütme ve geri alma akışını, snapshot zorunluluğunu ve servis/temizlik
  sonuçlarını; `file_dialog` testleri atomik dışa aktarmayı, üzerine yazma korumasını,
  CSV filtresi/sembolik bağlantı listelemeyi, açma kipinde ad/yol/`~/` çözümlemeyi,
  dizine geçmeyi ve dosya adı doğrulamasını sınar; `i18n` testi İngilizce sözlükte
  dinamik yer tutucu çevirisini; `isolate` testleri CPU bölümleme, systemd sürüm
  ayrıştırma ve kapsam argv'sini geçici durum dizinlerinde (`ABREK_STATE_DIR`) sınar;
  testler sistem ayarı değiştirmez ve gerçek root çağırmaz.
- `tests/test_privhelper.py`: `assets/privhelper.py` içindeki `irq_affinity`, yönetilen
  yapılandırma yazımı/geri yükleme (`config_restore`, yedekleme, sembolik bağlantı reddi,
  başarısız atomik yazmada eski dosyanın korunması), `scx_set` ön doğrulaması ve
  başarısızlıkta yapılandırma/servis geri alma, `scx_restart`/`scx_stop` etkinlik
  durumu, sysctl okuma/yazma hatasında geri alma ve `/tmp` kısmi temizlik hatasını sahte
  dosya sistemleri/mock'larla sınar; gerçek sistem ayarlarına dokunmaz.
  `PYTHONDONTWRITEBYTECODE=1 python3 tests/test_privhelper.py` ile çalıştırılır.
- Rust testleri ayrıca snapshot yönetilen yapılandırma alanlarını (`ABREK_ETC_ROOT`
  fikstür kökü), `scx_loader_enabled` geri yüklemesini, yönetilen yapılandırmaların
  birebir geri yazılmasını, öneri kapsamlarını/yeniden başlatma açıklamalarını,
  yazma hatasında bekleyen oturum kaydının uygulanmamasını ve bozuk kayıtların
  korunmasını, ayrıcalıklı komut zaman aşımında süreç grubunun sonlandırılmasını sınar.
- GitHub Actions iş akışı (`.github/workflows/ci.yml`): kabuk sözdizimi, `--locked`
  fmt/clippy/test, Python privhelper testleri, release derlemesi ve CLI duman testleri
  (`kesif`, `kiyasla`, `oturum`, `olc`, `run --plan`, `irq planla`).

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
