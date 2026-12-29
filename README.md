# Abrek Optimizer

Release: [v0.4.0](https://github.com/Abrek34/abrek-optimizer/releases/tag/v0.4.0)

![tests](https://github.com/Abrek34/abrek-optimizer/actions/workflows/tests.yml/badge.svg)
![python](https://img.shields.io/badge/python-%E2%89%A53.10-blue)
![license](https://img.shields.io/badge/license-personal-orange)

Linux için **Abrek Optimizer**: kaldırma + sistem temizleme + performans izleme + **oyun başına profil** aracı. PySide6 (Qt6) ile yazıldı, **KDE Plasma + Wayland**'da test edildi ve **Arch / CachyOS / Debian-Ubuntu / Fedora / openSUSE** üzerinde paket yöneticisini otomatik tespit eder.

## Yenilikler (v0.4.0)

- **Grafik kurulum & kaldırma sihirbazı (`./install-gui.sh`)**:
  - Temiz bir kopyada (`.venv` yokken) da çalışır: eksik `python3` / `venv` / `pip` sistem paketlerini
    (sudo veya pkexec ile) kurar, `.venv` oluşturur, `PySide6-Essentials` + `psutil` yükler ve sihirbazı açar.
  - Terminal yoksa (dosya yöneticisinden çift tık) kendini bir terminal penceresinde (konsole, gnome-terminal,
    kgx, xfce4-terminal, kitty, alacritty, foot, xterm...) yeniden başlatır; hiçbiri yoksa `kdialog`/`zenity`
    ile hata gösterir.
  - **Sudo şifresi** yalnızca gerekliyse sorulur (eksik sistem paketi veya oyun aracı varsa); şifre
    bellekte tutulur, kaydedilmez. Sistem paketleri kurulu ise sudo hiç istenmez.
  - Seçenekler: **sistem bağımlılıkları + Qt kütüphaneleri**, **oyun araçları** (gamemode, mangohud,
    gamescope, scx-scheds, cachyos-settings, proton-cachyos, ananicy-cpp, irqbalance — dağıtıma göre
    depoda olmayanlar atlanır) ve isteğe bağlı **NOPASSWD sudo kuralı** (varsayılan kapalı).
  - Adım göstergeleri, ilerleme çubuğu, canlı günlük (otomatik olarak
    `~/.local/state/abrek-optimizer/install.log` dosyasına kaydedilir), **Uygulamayı Başlat** ve
    onaylı **Kaldır** düğmeleri. Kurulum sırasında pencere kapatılmaz.
- **`install.sh` yenilendi**: `--gaming-tools`, `--yes`, `--system-only`, `--skip-system`,
  `--sudoers` / `--no-sudoers`, `--check-missing`, `--uninstall` (`--keep-venv`), `--help`.
  apt / dnf / pacman / zypper için paket listeleri; toplu kurulum başarısız olursa paketleri tek tek
  dener, depoda olmayanları atlar; `apt-get update` / `pacman -Sy` (yalnızca sync veritabanı yoksa) /
  `zypper refresh` otomatik yapılır. Çekirdek paketler sonrası `python3` + `venv/ensurepip` doğrulanır.
- **Daha hafif bağımlılık**: tam `PySide6` (~280 MB) yerine `PySide6-Essentials` (~85 MB) kullanılır;
  uygulamanın ihtiyaç duyduğu QtCore/QtGui/QtWidgets bileşenlerinin tamamı bu pakettedir.
- **Arayüz durumu hatırlanır**: pencere boyutu/konumu ve son seçili sekme `~/.config/abrek/ui.json`
  dosyasında saklanır; dil değiştirince açık sekme korunur. **Görünüm** menüsü ile `Ctrl+1 … Ctrl+9`,
  `Ctrl+0` kısayolları eklendi.
- **Oyun Profilleri sekmesi (10 oyun)**: Steam oyunlarınız için küratörlü performans profilleri —
  `Counter-Strike 2 (730)`, `Hogwarts Legacy (990080)`, `Cyberpunk 2077 (1091500)`,
  `Elden Ring (1245620)`, `Baldur's Gate 3 (1086940)`, `Red Dead Redemption 2 (1174180)`,
  `The Witcher 3 (292030)`, `Dota 2 (570)`, `Helldivers 2 (553850)`, `Black Myth: Wukong (2358720)`.
  Her oyun için:
  - **Başlatma Seçenekleri**: hazır reçeteler (kopyala-yapıştır) + kendi seçeneklerini oluşturma
    (ortam değişkenleri, `prime-run` / `game-performance` / `gamemoderun` / `mangohud` / `gamescope`,
    oyun argümanları) ve anlık doğrulama (`%command%` tam olarak bir kez, kanonik sarmalayıcı sırası,
    gamescope için `--mangoapp --`).
  - **Sistem Optimizasyonları (bu oyun için)**: durum-farkında 19 tweak (vm.max_map_count, CPU governor/EPP,
    BBR, zram/swappiness, THP, scx_bpfland, GameMode, MangoHud, Gamescope, shader önbelleği limiti,
    NVIDIA/AMD GPU, KWin AllowTearing + düşük gecikme politikası, PipeWire RT, ananicy-cpp çakışması,
    Proton-CachyOS, game-performance). Uygun / uygulanmalı / manuel rozetleri, tek tek veya
    **Eksikleri uygula** ile toplu uygulama planı.
  - **Grafik Ayarları**: 6 GB / 8 GB / 12 GB+ VRAM kademesine göre filtrelenebilir öneri tablosu.
  - **İpuçları, Bilinen Sorunlar & Proton Notları, Kaynaklar** (ProtonDB, Proton GitHub, PCGamingWiki,
    CachyOS/Arch Wiki).
  - **Steam kütüphanesi taraması** (`libraryfolders.vdf` + `appmanifest_*.acf`): kurulu oyun rozeti,
    "Kurulu oyunlar" filtresi, Steam'de başlatma (`steam://rungameid/...`).
  - **Shader önbelleği temizliği**: `steamapps/shadercache/<appid>` ve Hogwarts Legacy gibi ek konumlar
    (`compatdata/<appid>/pfx/.../*.ushaderprecache`) için boyut gösterimi ve güvenli temizlik.
- **Yenilenen arayüz**: koyu tema (Fusion + QPalette + global QSS), özel SVG ikonlar (uygulama, sekme,
  onay kutusu, açılır ok), başlık kartı (sistem rozetleri: çekirdek, oturum, CPU, RAM), renk kodlu
  özet ölçerleri ve sağlık skoru kartı. Kart; kritik/uyarı önerilerini başlık + kısa açıklamayla
  ("neden uyarı veriyor?") listeler, bilgi önerisi sayısını gösterir; karta veya "Önerileri gör →"
  bağlantısına tıklayınca Oyun Modu → Öneriler sekmesi açılır. İpucu tüm önerileri açıklamalarıyla
  gösterir.
- **Oyun Modu alt sekmeleri**: uzun tek sayfa yerine 6 kaydırılabilir alt sekme —
  Öneriler · CPU & Güç · Bellek & Ağ · GPU & Masaüstü · Araçlar & Servisler · Profiller & Snapshot.
- KWin `AllowTearing` ve `LatencyPolicy` artık gerçekten okunuyor; tearing zaten açıksa öneri tekrar
  üretilmiyor.
- Türkçe / İngilizce arayüz çevirileri yeni sekmeler ve bileşenler için tamamlandı.
- Testler: **92 test** (oyun kütüphanesi, launch oluşturucu/doğrulayıcı, tweak durum mantığı, Steam
  kütüphanesi + shader önbelleği, tema, Oyun Profilleri sekmesi, kurulum betikleri ve kurulum GUI
  akışları) + ruff lint.

## Özellikler

- **Özet**: CPU/RAM/GPU/Disk canlı ölçerleri, açık kalma/sıcaklık/yük bilgisi, sistem durumu ve sağlık skoru. Sağlık kartı (`100 − 15×kritik − 5×uyarı`) kritik ve uyarı önerilerini başlık + açıklamayla listeler (ör. hangi servis kapalı, bu yüzden ne devre dışı kalıyor); tıklayınca Oyun Modu → Öneriler sekmesine gider.
- **Paketler / Kaldırma**: Yüklü tüm paketleri listeler, arama yapar, çoklu seçimle kaldırır, yetim paketleri (`autoremove`) ve paket önbelleğini temizler. Arch'ta `pacman -Rns`, Debian'da `apt purge`, Fedora'da `dnf remove`, openSUSE'de `zypper rm --clean-deps`.
- **Temizleme**: `~/.cache`, çöp kutusu, thumbnail önbelleği, tarayıcı cache'leri (Firefox/Chromium/Brave), `/tmp`, `journalctl` log'ları, paket yöneticisi cache'i (`/var/cache/...`). Önce **tara → boyutları gör → seç → temizle**.
- **Başlangıç (Autostart)**: `~/.config/autostart` ve `/etc/xdg/autostart` altındaki `.desktop` girdilerini listeler, tek tıkla devre dışı bırakır (sistem girdileri için kullanıcı dizinine override yazar).
- **Performans**: CPU/RAM/Swap/Disk canlı çubukları, zaman serisi grafiği, yük ortalaması, en çok bellek kullanan süreçler, tek tıkla `SIGTERM` gönderme.
- **Oyun Modu**: alt sekmelere ayrılmış sistemsel optimizasyon paneli — öneriler (scx scheduler, EPP, BBR, zram, THP, KWin tearing...), CPU/güç, bellek/ağ, GPU/masaüstü, araçlar/servisler ve profil/snapshot yönetimi; durum-farkında ve geri alınabilir.
- **Oyun Profilleri**: oyun başına başlatma seçenekleri, sistem tweak'leri, grafik ayarları, ipuçları ve shader önbelleği araçları (yukarıda ayrıntılı).
- **Snapshot / Geri Yükle**: optimizasyon uygulamadan önce mevcut sistem ayarlarını (governor, EPP, PPD, swappiness, THP, TCP, scx, KWin) anlık görüntü olarak kaydet; sorun olursa tek tıkla önceki duruma dön.
- **Disk Analizi**: du tabanlı en büyük 20 klasör.
- **Rapor**: sağlık skoru + öneri listesi + trend + benchmark + son işlemler.
- **Geçmiş**: tüm işlem kayıtları (JSONL).
- **Trend**: saatlik sağlık skoru/disk/bellek örnekleri.

## Kurulum & Çalıştırma

Depoyu klonlayın (veya ZIP'ten çıkarın) ve klasöre girin:

```bash
git clone https://github.com/Abrek34/abrek-optimizer.git
cd abrek-optimizer
```

### Seçenek 1 — `./install-gui.sh` (önerilen, grafik sihirbaz)

```bash
./install-gui.sh
```

Dosya yöneticisinden `install-gui.sh` dosyasına çift tıklamak da çalışır (terminal yoksa kendini
terminalde açar). Sihirbaz:

1. Eksikse `python3`, `venv`, `pip` sistem paketlerini kurar (terminalde sudo şifresi sorar).
2. Proje `.venv` ortamını oluşturur ve `PySide6-Essentials` + `psutil` yükler.
3. Ortamı denetler: eksik sistem paketleri varsa **sudo şifresini bir kez** kendi penceresinde ister
   (şifre kaydedilmez). Sistem paketleri zaten kuruluysa sudo hiç sorulmaz.
4. Seçtiğiniz adımları çalıştırır: sistem bağımlılıkları + Qt kütüphaneleri, isteğe bağlı oyun araçları
   ve isteğe bağlı NOPASSWD sudo kuralı (varsayılan **kapalı**).
5. `.venv` içine uygulamayı (`pip install -e .`), `~/.local/bin/abrek-optimizer` komutunu,
   `~/.local/share/applications/AbrekOptimizer.desktop` menü girdisini ve ikonu kurar; doğrular.
6. **Uygulamayı Başlat** ile uygulamayı açar; **Kaldır** ile kullanıcı kurulumunu (.venv dâhil) kaldırır.

> Sistem paketleri ve oyun araçları dağıtımın paket yöneticisiyle (pacman/apt/dnf/zypper) kurulur.
> Depoda bulunmayan paketler atlanır; kurulum günlüğü `~/.local/state/abrek-optimizer/install.log`
> dosyasına yazılır.

### Seçenek 2 — `./run.sh` (hızlı başlangıç, kurulum gerektirmez)

```bash
./run.sh
```

`run.sh` bozuk/eksik bir `.venv` varsa yeniden kurar, `requirements.txt` değiştiyse bağımlılıkları
(`PySide6-Essentials`, `psutil`) yükler, sonra programı başlatır. Hata durumunda `./install-gui.sh`
çalıştırmanızı öneren mesajlar gösterir.

### Seçenek 3 — `./install.sh` (komut satırı)

```bash
./install.sh                    # sistem paketleri + Qt kütüphaneleri + kullanıcı kurulumu
./install.sh --gaming-tools     # oyun araçlarını da kur (gamemode, mangohud, gamescope...)
./install.sh --yes              # etkileşimsiz (sudoers sorusu sorulmaz)
./install.sh --skip-system      # yalnız kullanıcı kurulumu (.venv, pip, komut, menü, ikon)
./install.sh --system-only      # yalnız sistem paketleri (sudo/root ile; GUI de kullanır)
./install.sh --add-sudoers      # yalnız NOPASSWD sudoers kuralını ekle
./install.sh --uninstall        # komut + menü girdisi + ikon + .venv kaldırılır
./install.sh --uninstall --keep-venv
./install.sh --help
```

- Sistem adımı yalnızca eksik paket varsa paket yöneticisini çalıştırır; eksik yoksa sudo istemez.
- `apt-get` için liste güncellenir; `pacman` yalnızca sync veritabanı hiç yoksa `-Sy` yapar.
- Toplu kurulum başarısız olursa paketler tek tek denenir; depoda olmayanlar uyarıyla atlanır.
- Etkileşimli terminalde isteğe bağlı olarak NOPASSWD sudo kuralı (`/etc/sudoers.d/90-abrek-optimizer`)
  sorulur; `--no-sudoers` ile hiç sorulmaz.

### Seçenek 4 — `pip install .` (pyproject ile)

```bash
python3 -m venv .venv
.venv/bin/pip install .
.venv/bin/abrek-optimizer
```

`pyproject.toml` sürümü **dinamiktir**: tek doğruluk kaynağı
`abrekoptimizer/__init__.py` içindeki `__version__` değişkenidir (`0.4.0`),
pyproject'e elle sürüm yazılmaz. Konsol scripti: `abrek-optimizer`.
Paket verisi olarak `abrekoptimizer/assets/*.svg` dosyaları da kurulur.

`~/.local/bin` PATH'te değilse terminalde gösterilen notu uygulayın:
`export PATH="$HOME/.local/bin:$PATH"`.

> Arch / CachyOS'ta sistem `python` ile sorun yaşarsanız: `sudo pacman -S python python-pip` yeterlidir.
> (Sanal ortam zaten ayrı.) Debian/Ubuntu'da `python3-venv` paketi gerekir.

### Desktop dosyası

Kaynak `AbrekOptimizer.desktop` dosyası `Exec=abrek-optimizer` kullanır (placeholder yol içermez).
`install.sh` / kurulum sihirbazı kopyayı `~/.local/share/applications/` altına yazarken `Exec=` ve
`TryExec=` alanlarını mutlak wrapper yoluna göre günceller (`Exec="…"` biçiminde, boşluklu yollar dâhil).
`desktop-file-validate` ile doğrulanmıştır.

## Testler

```bash
QT_QPA_PLATFORM=offscreen .venv/bin/python -m pytest -q      # 92 test
ruff check abrekoptimizer/ tests/ installer.py
```

Başlıca test dosyaları:

- `tests/test_core.py` — paket yöneticisi, temizleyici, profiller, snapshot, gameopt, komut üretimi.
- `tests/test_games.py` — oyun kütüphanesi bütünlüğü, launch seçenekleri oluşturucu/doğrulayıcı, tweak
  durum mantığı, Steam kütüphanesi + shader önbelleği, tema ve Oyun Profilleri sekmesi.
- `tests/test_ui.py` — ana pencere (10 sekme, Görünüm menüsü, sekme hatırlama) ve Oyun Modu duman testleri.
- `tests/test_installer.py` — kabuk betikleri sözdizimi, `--help` / `--check-missing` / `--uninstall`,
  `installer.py` yardımcıları ve sahte `install.sh` + geçici `HOME` ile uçtan uca kurulum/kaldırma/hata
  GUI akışları.

CI (`.github/workflows/tests.yml`) her push ve PR'da ruff + testleri çalıştırır.

## Güvenlik

- **Kurulum sihirbazı** sudo şifresini yalnızca sistem paketleri veya oyun araçları gerçekten
  kurulacaksa sorar; şifre bellekte tutulur, diske yazılmaz. NOPASSWD sudo kuralı varsayılan olarak
  kapalıdır ve yalnızca açıkça işaretlenirse eklenir.
- `install.sh` sistem paketlerini dağıtımın paket yöneticisiyle kurar; hiçbir paket kaldırılmaz,
  sistem yapılandırması değiştirilmez. `--uninstall` yalnızca kullanıcı dosyalarını (komut, menü girdisi,
  ikon, `.venv`) ve varsa `90-abrek-optimizer` sudoers dosyasını kaldırır; proje klasörüne ve ayarlara
  dokunmaz.
- Uygulama içindeki `sudo` gerektiren tüm işlemler kullanıcı onayı ister; NOPASSWD kuralı kurulursa
  şifre sorulmaz, aksi hâlde komut terminalde şifre ister. Uygulama GUI'si şifre saklamaz.
- Temizleme öğeleri **işaretlemeli**dir; yanlışlıkla bir şey silinmez. Onay penceresi her destrüktif
  işlemden önce çıkar. Hiçbir paket önyüklemesinde otomatik silme yoktur.
- **Paket adı doğrulaması**: kaldırma işlemleri yalnızca paket listesinden seçilen geçerli
  paket adlarıyla çalışır; ad boş veya tanınmıyorsa işlem iptal edilir.
- **Shader önbelleği temizliği** yalnızca ilgili oyunun `steamapps/shadercache/<appid>` ve
  profilde tanımlı ek klasörlerdeki dosyaları siler; klasörlere ve başka dosyalara dokunmaz.
  Steam kütüphanesi yalnızca okunur.
- Kullanıcı seviyesi dosyalar (`.venv`, `~/.local/bin`, `~/.local/share/applications`,
  `~/.local/share/icons`) kullanıcı hesabıyla oluşturulur; yalnızca sistem paketleri kurulumu root
  yetkisi kullanır.

## Proje yapısı

```
abrek-optimizer/
├── run.sh                  # venv kur/sağlık kontrolü + başlat (hızlı başlangıç)
├── install.sh              # kurulum / kaldırma / denetim CLI betiği (CLI + GUI ortak)
├── install-gui.sh          # grafik kurulum başlatıcı (eksikleri otomatik kurar)
├── installer.py            # PySide6 kurulum / güncelleme / kaldırma sihirbazı
├── pyproject.toml          # paket tanımı (dinamik sürüm, assets paket verisi, ruff/pytest ayarları)
├── requirements.txt        # PySide6-Essentials, psutil
├── AbrekOptimizer.desktop  # menü girdisi (Exec=abrek-optimizer; kurulumda mutlak yola çevrilir)
├── assets/
│   └── abrek-optimizer.svg # uygulama ikonu (menü + pencere)
├── abrekoptimizer/
│   ├── __main__.py         # giriş noktası: main() (tema + ikon + pencere adı)
│   ├── i18n.py             # TR/EN çeviriler
│   ├── assets/             # paket içi SVG ikonlar (app, chevron, check)
│   ├── core/
│   │   ├── pkgmanager.py   # apt/dnf/pacman/zypper soyutlaması
│   │   ├── cleaner.py      # cache/log/tmp temizleyici (+korumalı dizinler)
│   │   ├── autostart.py    # XDG autostart + systemd user servisleri
│   │   ├── perfmon.py      # psutil tabanlı izleme
│   │   ├── gameopt/        # oyun/sistem optimizasyonu (paket)
│   │   │   ├── models.py   # Status, Recommendation (KWin alanları dahil)
│   │   │   ├── detect.py   # sistem durumu tespiti
│   │   │   ├── commands.py # komut üreticileri
│   │   │   ├── recommendations.py # öneri motoru
│   │   │   └── _helpers.py # ortak yardımcılar
│   │   ├── games/          # oyun profilleri (paket)
│   │   │   ├── models.py   # GameProfile, LaunchConfig, LaunchPreset, GraphicsSetting
│   │   │   ├── launch.py   # Steam launch options oluşturucu + doğrulayıcı
│   │   │   ├── cache.py    # Steam kütüphanesi, shader önbelleği, environment.d
│   │   │   ├── tweaks.py   # 19 durum-farkında tweak + uygulama planı
│   │   │   └── library.py  # 10 oyunluk küratörlü kütüphane
│   │   ├── profiles.py     # profil kaydet/yükle
│   │   ├── snapshot.py     # sistem anlık görüntüsü & geri yükleme
│   │   ├── history.py      # işlem geçmişi (JSONL)
│   │   ├── trend.py        # saatlik sağlık skoru trendi
│   │   └── applog.py       # log altyapısı
│   └── ui/
│       ├── main_window.py  # PySide6 ana pencere (başlık kartı + 10 sekme + Görünüm menüsü + durum kaydı)
│       ├── theme.py        # koyu tema: palet, QSS, ikonlar, widget yardımcıları
│       ├── overview_tab.py # Özet: renkli ölçerler + sağlık skoru
│       ├── game_tab.py     # Oyun Modu (6 alt sekme)
│       ├── games_tab.py    # Oyun Profilleri sekmesi
│       ├── runtime.py      # komut çalıştırma yardımcıları
│       ├── *_tab.py        # diğer sekme modülleri (packages, cleaner, perf, ...)
│       └── charts.py       # zaman serisi grafiği
├── tests/                  # pytest + pytest-qt (92 test; test_installer.py dâhil)
└── README.md
```

## Yol haritası / geliştirme fikirleri

- **Otomatik güncelleme**: GitHub Releases API ile yeni sürüm denetimi ve tek tıkla güncelleme.
- **Ek oyunlar ve platformlar**: Lutris/Heroic/Epic kütüphaneleri, 20+ oyun; ProtonDB/PCGamingWiki
  verilerini çevrim içi tazeleme ve önbellekleme.
- **CLI modu**: `abrek-optimizer status|apply|profile` komutları; sistem durumunu JSON raporlama.
- **Paketleme**: GitHub Actions ile `.pkg.tar.zst`, `.deb`, `.rpm` ve AppImage üretimi; AUR PKGBUILD.
- **Yedekleme & profil paylaşımı**: oyun profillerini JSON içe/dışa aktarma, tam sistem yedeği.
- **Tepsi simgesi**: hızlı Oyun Modu anahtarı ve anlık sıcaklık/FPS göstergesi.
- **MangoHud/Gamescope yapılandırma düzenleyicisi**: hazır şablonlar ve önizleme.
- **Benchmark karşılaştırma**: önce/sonra skor geçmişi ve grafik.
- **Ek diller**: arayüz çevirileri için dil paketi altyapısı (Almanca, Rusça...).
- **Erişilebilirlik**: yüksek DPI testleri, ekran okuyucu etiketleri, klavye ile tam gezinme.

## Lisans

Kişisel kullanım. İstediğiniz gibi değiştirin.
