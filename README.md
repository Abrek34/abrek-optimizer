# Abrek Optimizer

Release: [v0.5.1](https://github.com/Abrek34/abrek-optimizer/releases/tag/v0.5.1)

![tests](https://github.com/Abrek34/abrek-optimizer/actions/workflows/tests.yml/badge.svg)
![python](https://img.shields.io/badge/python-%E2%89%A53.10-blue)
![license](https://img.shields.io/badge/license-personal-orange)

Linux için **Abrek Optimizer**: kaldırma + sistem temizleme + performans izleme + **oyun başına profil** aracı. PySide6 (Qt6) ile yazıldı, **KDE Plasma + Wayland**'da test edildi ve **Arch / CachyOS / Debian-Ubuntu / Fedora / openSUSE** üzerinde paket yöneticisini otomatik tespit eder.

## Düzeltmeler (v0.5.1)

- **Hibrit GPU tespiti**: `lspci -mm` sınıf/üretici alanlarına göre doğru ayrıştırılıyor; Intel iGPU + AMD ayrık GPU'lu sistemlerde birincil ekran kartı (VGA) seçilir, ikincil AMD kart yanlışlıkla birincil sanılmaz ve GPU model adı doğru görünür.
- **Pasif/askıdaki AMD GPU'da gereksiz öneri ve hata giderildi**: `power_dpm_force_performance_level` okunamıyorsa AMD performans seviyesi önerisi üretilmez; Doctor bunu hata değil bilgi olarak raporlar. Böylece yazma denemesi `ETIMEDOUT` verip sonraki adımları gereksiz yere atlatmaz.
- **Plan günlüğü temizliği**: Yardımcının iç `__ABREK_RESULT__` JSON satırı artık kullanıcı günlüğüne basılmaz; adım sonuçları düzenli biçimde gösterilir.

## Yenilikler (v0.5.0)

- **Güvenli ayrıcalıklı yardımcı (`privhelper.py` + `pkexec`)**: Uygulama içi root işlemleri artık
  NOPASSWD sudoers kuralı yerine, root sahipli ve yalnızca izin verilen işlemleri çalıştıran
  `pkexec` yardımcısı üzerinden yürütülür.
  - Yardımcı `/usr/local/lib/abrek-optimizer/privhelper.py` (AUR paketinde
    `/usr/lib/abrek-optimizer/privhelper.py`) konumuna root sahipli `0755` kurulur.
  - İstek JSON olarak stdin'den alınır, tüm işlemler çalıştırılmadan önce doğrulanır (fail-closed);
    kabuk kullanılmaz, ops parametreleri ve sysctl anahtarları beyaz listeyle sınırlıdır; dosya ve üst
    dizin sahiplik/izin kontrolleri yapılır.
  - Eski `/etc/sudoers.d/90-abrek-optimizer` kuralı kurulumda/kaldırmada otomatik temizlenir;
    `install.sh --install-helper`, `--remove-helper`, `--skip-helper` ve `--check-missing` desteklenir.
  - Helper bulunamazsa veya `pkexec` yoksa işlem terminalde sudo ile çalıştırma yedeğine düşer;
    yedek yol otomatik snapshot'tan **önce** onay ister.
- **Güvenilir snapshot, adım adım uygulama, geri alma ve fark**:
  - Her uygulama/geri alma öncesi otomatik snapshot alınır; son işlem kaydı sayesinde hatalı veya
    yarıda kalan işlemlerde bile "son işlemi geri al" kullanılabilir. Otomatik snapshot'lar budanır,
    boş/artık dosyalar temizlenir.
  - Ayrıcalıklı adımlar tek `pkexec` isteğinde birleştirilir; adımlar sırayla yürütülür ve ilk hatada
    kalanlar atlanır. Uygulama sonrası önce/sonra farkı ve sağlık skoru değişimi Öneriler sekmesinde
    gösterilir.
  - Kategori filtreli geri yükleme: yalnızca dokunulan kategoriler geri alınır. `vm.max_map_count`,
    AMD GPU performans seviyesi, AMD 3D V-Cache, sürüm ekli scx adları (`scx_bpfland` gibi) ve Abrek
    sysctl dosyaları (içerik/geri yükleme ya da temizleme) güvenilir biçimde ele alınır.
- **Steam oyun sarmalayıcısı**: Başlatma seçenekleri oluşturucuda **Abrek sarmalayıcısı** seçeneği
  (`abrek-optimizer --game <appid> %command%`) eklendi. Oyun açılmadan önce otomatik snapshot alınır,
  oyunun oturum-güvenli tweak'leri ve aynı adı taşıyan kayıtlı profil uygulanır; oyun çıkışında yalnızca
  dokunulan kategoriler geri yüklenir. Ayarlar uygulanamazsa veya geri alınamazsa oyun yine başlar,
  uyarı loga yazılır; geri yükleme başarısızsa snapshot korunur.
- **MangoHud FPS / 1% low karşılaştırması**: Rapor sekmesinde MangoHud CSV loglarını tarayıp veya
  seçip iki ölçümü karşılaştıran panel: ortalama FPS, 1% low, minimum/maksimum FPS, örnek sayısı, süre,
  GPU/CPU yükü ve yüzdelik değişim tablosu; belirgin kazanç/gerileme değerlendirmesi.
- **Doctor sekmesi ve CLI**: `abrek-optimizer --doctor` (metin) / `--doctor --json` (makine okunur)
  ve `Ctrl+Shift+D` sekmesi; sistem sağlık denetimi yapar, yalnızca `error` durumunda çıkış kodu 1
  döndürür. Kontroller: privhelper/pkexec, eski sudoers, çekirdek, governor/EPP, PPD, TCP (BBR/fq),
  swappiness, zram, THP, vm.max_map_count, scx, ananicy-cpp/GameMode çakışması, AMD GPU seviyesi,
  AMD 3D V-Cache, PipeWire RT, mitigations, oyun araçları, KWin tearing/gecikme ve Abrek sysctl dosyası.
- **İsteğe bağlı güncelleme denetimi**: Ayarlar menüsünden açılıp kapatılır (varsayılan **kapalı**);
  GitHub Releases API kullanılır, 24 saatlik önbellek/aralık vardır. CLI: `abrek-optimizer --check-update`.
- **Hızlı arama (`Ctrl+K`)**: Sekmeler, alt sekmeler, oyun profilleri ve komutlar arasında Türkçe
  karakter duyarlı olmayan anlık arama; `↑↓` / `Enter` / `Esc` ile gezinme. Görünüm menüsünde
  `Ctrl+1…9`, `Ctrl+0`, Doctor için `Ctrl+Shift+D` kısayolları.
- **AUR paketleme ve doğrulama**: `packaging/aur/PKGBUILD` + `.SRCINFO` (pyside6, python-psutil,
  root yardımcı, desktop/ikon kurulumu; ilk yayın öncesi `updpkgsums` notu) ve yerel/CI için
  `scripts/check.sh` (kabuk sözdizimi, sürüm/paket tutarlılığı, ruff, offscreen pytest, CLI duman testi).
- **Test kapsamı**: 176 test — helper protokolü/doğrulama/güvenlik, snapshot ve geri yükleme, gamewrap,
  FPS log analizi, Doctor, güncelleme, CLI, runtime helper/terminal akışları, arayüz panelleri, AUR ve
  kurulum betikleri. Ruff lint temiz.

## Özellikler

- **Özet**: CPU/RAM/GPU/Disk canlı ölçerleri, açık kalma/sıcaklık/yük bilgisi, sistem durumu ve sağlık skoru. Sağlık kartı (`100 − 15×kritik − 5×uyarı`) kritik ve uyarı önerilerini başlık + açıklamayla listeler (ör. hangi servis kapalı, bu yüzden ne devre dışı kalıyor); tıklayınca Oyun Modu → Öneriler sekmesine gider.
- **Paketler / Kaldırma**: Yüklü tüm paketleri listeler, arama yapar, çoklu seçimle kaldırır, yetim paketleri (`autoremove`) ve paket önbelleğini temizler. Arch'ta `pacman -Rns`, Debian'da `apt purge`, Fedora'da `dnf remove`, openSUSE'de `zypper rm --clean-deps`.
- **Temizleme**: `~/.cache`, çöp kutusu, thumbnail önbelleği, tarayıcı cache'leri (Firefox/Chromium/Brave), `/tmp`, `journalctl` log'ları, paket yöneticisi cache'i (`/var/cache/...`). Önce **tara → boyutları gör → seç → temizle**.
- **Başlangıç (Autostart)**: `~/.config/autostart` ve `/etc/xdg/autostart` altındaki `.desktop` girdilerini listeler, tek tıkla devre dışı bırakır (sistem girdileri için kullanıcı dizinine override yazar).
- **Performans**: CPU/RAM/Swap/Disk canlı çubukları, zaman serisi grafiği, yük ortalaması, en çok bellek kullanan süreçler, tek tıkla `SIGTERM` gönderme.
- **Oyun Modu**: alt sekmelere ayrılmış sistemsel optimizasyon paneli — öneriler (scx scheduler, EPP, BBR, zram, THP, KWin tearing...), CPU/güç, bellek/ağ, GPU/masaüstü, araçlar/servisler ve profil/snapshot yönetimi; durum-farkında ve geri alınabilir.
- **Oyun Profilleri**: oyun başına başlatma seçenekleri, sistem tweak'leri, grafik ayarları, ipuçları ve shader önbelleği araçları (yukarıda ayrıntılı).
- **Snapshot / Geri Yükle**: optimizasyon uygulamadan önce mevcut sistem ayarlarını (governor, EPP, PPD, swappiness, vm.max_map_count, THP, TCP, scx, AMD GPU seviyesi/3D V-Cache, KWin, Abrek sysctl dosyaları) otomatik anlık görüntü olarak kaydet; kategori filtreli geri yükleme, önce/sonra farkı ve "son işlemi geri al" ile sorun olursa önceki duruma dön.
- **Disk Analizi**: du tabanlı en büyük 20 klasör.
- **Rapor**: sağlık skoru + öneri listesi + trend + benchmark + son işlemler + MangoHud FPS / 1% low karşılaştırma paneli.
- **Geçmiş**: tüm işlem kayıtları (JSONL).
- **Doctor**: uygulama içi sağlık denetimi (kart görünümü, JSON kopyala) ve `--doctor [--json]` CLI çıktısı.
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
   ve varsayılan **açık** olan pkexec yardımcısı (`privhelper.py`). NOPASSWD sudoers kuralı **yazılmaz**;
   eski `90-abrek-optimizer` kuralı varsa temizlenir.
5. `.venv` içine uygulamayı (`pip install -e .`), `~/.local/bin/abrek-optimizer` komutunu,
   `~/.local/share/applications/AbrekOptimizer.desktop` menü girdisini ve ikonu kurar; doğrular.
6. **Uygulamayı Başlat** ile uygulamayı açar; **Kaldır** ile kullanıcı kurulumunu (.venv dâhil) ve
   sistemde kurulu yardımcıyı/eski sudoers kuralını kaldırır (root yetkisi gerekir).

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
./install.sh                    # sistem paketleri + Qt kütüphaneleri + yardımcı + kullanıcı kurulumu
./install.sh --gaming-tools     # oyun araçlarını da kur (gamemode, mangohud, gamescope...)
./install.sh --yes              # etkileşimsiz kurulum
./install.sh --skip-system      # yalnız kullanıcı kurulumu (.venv, pip, komut, menü, ikon)
./install.sh --system-only      # yalnız sistem paketleri + privhelper (sudo/root ile; GUI de kullanır)
./install.sh --skip-helper      # privhelper kurulumunu atla
./install.sh --install-helper   # yalnız pkexec yardımcısını kur (sudo/root)
./install.sh --remove-helper    # yalnız yardımcıyı ve eski sudoers kuralını kaldır (sudo/root)
./install.sh --check-missing    # eksik paketleri ve helper 0|1 durumunu listele
./install.sh --uninstall        # komut + menü + ikon + .venv (+ root ise yardımcı/sudoers) kaldırılır
./install.sh --uninstall --keep-venv
./install.sh --help
```

- Sistem adımı yalnızca eksik paket varsa paket yöneticisini çalıştırır; eksik yoksa sudo istemez.
- `apt-get` için liste güncellenir; `pacman` yalnızca sync veritabanı hiç yoksa `-Sy` yapar.
- Toplu kurulum başarısız olursa paketler tek tek denenir; depoda olmayanlar uyarıyla atlanır.
- Ayrıcalıklı işlemler için NOPASSWD sudoers yerine `/usr/local/lib/abrek-optimizer/privhelper.py`
  root sahipli `0755` olarak kurulur; `pkexec` ile çağrılır. Eski `/etc/sudoers.d/90-abrek-optimizer`
  kuralı otomatik temizlenir. `--uninstall` root olarak çalıştırılırsa yardımcıyı da kaldırır;
  root değilse kalan yardımcı/eski kural için `sudo ./install.sh --remove-helper` önerilir.
- Arch/CachyOS için AUR paketleme dosyaları `packaging/aur/` altındadır (`PKGBUILD`, `.SRCINFO`,
  `README.md`); ilk yayın öncesi `sha256sums` alanını `updpkgsums` ile güncelleyin.

### Seçenek 4 — `pip install .` (pyproject ile)

```bash
python3 -m venv .venv
.venv/bin/pip install .
.venv/bin/abrek-optimizer
```

`pyproject.toml` sürümü **dinamiktir**: tek doğruluk kaynağı
`abrekoptimizer/__init__.py` içindeki `__version__` değişkenidir (`0.5.1`),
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
bash scripts/check.sh                                        # sözdizimi + sürüm + ruff + pytest + CLI
QT_QPA_PLATFORM=offscreen .venv/bin/python -m pytest -q      # 176 test
.venv/bin/ruff check abrekoptimizer/ tests/ installer.py packaging/ scripts/
```

Başlıca test dosyaları:

- `tests/test_core.py` — paket yöneticisi, temizleyici, profiller, snapshot, gameopt, komut üretimi.
- `tests/test_games.py` — oyun kütüphanesi bütünlüğü, launch seçenekleri oluşturucu/doğrulayıcı, tweak
  durum mantığı, Steam kütüphanesi + shader önbelleği, tema ve Oyun Profilleri sekmesi.
- `tests/test_ui.py` — ana pencere (11 sekme, Görünüm menüsü/kısayollar, hızlı arama, Doctor), Oyun Modu
  ve Özet sağlık kartı duman testleri.
- `tests/test_installer.py` — kabuk betikleri sözdizimi, `--help` / `--check-missing` / `--install-helper`
  / `--remove-helper` / `--uninstall`, helper güven/izin kontrolleri, `installer.py` yardımcıları ve sahte
  `install.sh` + geçici `HOME` ile uçtan uca kurulum/kaldırma/hata GUI akışları.
- `tests/test_v050_core.py` — privhelper doğrulama/beyaz liste/protokol/root-dışı red, privops istemcisi,
  snapshot otomatik/geri yükleme/filtre/fark, gamewrap (başarı/kısmi hata/geri yükleme), FPS log analizi,
  Doctor, güncelleme denetimi ve CLI (`--doctor`, `--check-update`, `--game`).
- `tests/test_v050_ui.py` — runtime helper/terminal fallback ve PlanRunner akışları, GameTab fark/skor
  gösterimi, FPS karşılaştırma paneli, Doctor sekmesi, hızlı arama komutları ve launch sarmalayıcısı.

`scripts/check.sh` sırasıyla kabuk sözdizimi (`install.sh`, `install-gui.sh`, `run.sh`,
`packaging/aur/PKGBUILD`), sürüm/paket tutarlılığı (`__init__.py` ↔ PKGBUILD ↔ `.SRCINFO` ↔ README),
ruff, offscreen pytest ve CLI duman testlerini çalıştırır. CI (`.github/workflows/tests.yml`) her push
ve PR'da bu betiği çalıştırır.

## Güvenlik

- **Kurulum sihirbazı** sudo şifresini yalnızca sistem paketleri veya oyun araçları gerçekten
  kurulacaksa sorar; şifre bellekte tutulur, diske yazılmaz. NOPASSWD sudoers kuralı hiç yazılmaz;
  varsa eski `90-abrek-optimizer` kuralı temizlenir.
- **Ayrıcalıklı yardımcı (`privhelper.py`)**: Root olarak çalışır ancak yalnızca sabit, izin verilen
  işlemleri (governor/EPP, sysctl beyaz listesi, THP, AMD GPU/X3D, scx, servisler, PipeWire RT, paket
  işlemleri, güvenli temizlik, journal) kabul eder. İstek önce bütünüyle doğrulanır (fail-closed),
  kabuk çalıştırılmaz; paket adları, sysctl anahtarları/değerleri, yollar ve servis adları beyaz
  listeyle denetlenir. Yardımcı dosyası ve üst dizinleri symlink olamaz, root sahipli olmalı ve grup/diğer
  yazılabilir olmamalıdır. `pipewire_rt` yalnızca `pkexec` çağıran kullanıcı (`PKEXEC_UID`) için işlem
  yapar.
- `install.sh` sistem paketlerini dağıtımın paket yöneticisiyle kurar; hiçbir paket kaldırılmaz,
  sistem yapılandırması değiştirilmez. `--uninstall` kullanıcı dosyalarını (komut, menü girdisi, ikon,
  `.venv`) kaldırır; root olarak çalıştırıldığında yardımcıyı ve eski sudoers dosyasını da siler, root
  değilse kalanlar için `sudo ./install.sh --remove-helper` önerir. Proje klasörüne ve ayarlara dokunmaz.
- Uygulama içindeki ayrıcalıklı tüm işlemler kullanıcı onayı ister ve mümkünse tek `pkexec` isteğiyle
  yardımcı üzerinden çalışır; yardımcı kurulu değilse kullanıcıya sorulduktan sonra terminalde sudo ile
  (şifreyi terminalde sorarak) çalıştırılır. Uygulama GUI'si şifre saklamaz.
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
│   ├── __main__.py         # giriş noktası: GUI, --doctor, --check-update, --game <appid>
│   ├── privhelper.py       # root yardımcı (pkexec; stdin JSON, izinli işlemler, kabuksuz)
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
│   │   ├── snapshot.py     # otomatik snapshot, kategori filtreli geri yükleme, fark
│   │   ├── privops.py      # pkexec yardımcı istemcisi + Command(.ops) + güven kontrolleri
│   │   ├── gamewrap.py     # abrek-optimizer --game <appid> oyun sarmalayıcısı
│   │   ├── fpslog.py       # MangoHud CSV ayrıştırma, FPS/1% low karşılaştırma
│   │   ├── doctor.py       # sistem sağlık denetimi + JSON/CLI raporu
│   │   ├── update.py       # GitHub Releases güncelleme denetimi (opt-in, 24 saat önbellek)
│   │   ├── history.py      # işlem geçmişi (JSONL)
│   │   ├── trend.py        # saatlik sağlık skoru trendi
│   │   └── applog.py       # log altyapısı
│   └── ui/
│       ├── main_window.py  # PySide6 ana pencere (başlık kartı + 11 sekme + Görünüm menüsü + durum kaydı)
│       ├── theme.py        # koyu tema: palet, QSS, ikonlar, widget yardımcıları
│       ├── overview_tab.py # Özet: renkli ölçerler + sağlık skoru
│       ├── game_tab.py     # Oyun Modu (6 alt sekme)
│       ├── games_tab.py    # Oyun Profilleri sekmesi
│       ├── runtime.py      # PlanRunner, adım adım çalıştırma, helper/terminal fallback
│       ├── doctor_tab.py   # Doctor sekmesi
│       ├── quick_search.py # Ctrl+K hızlı arama
│       ├── report_tab.py   # rapor + MangoHud FPS karşılaştırma paneli
│       ├── *_tab.py        # diğer sekme modülleri (packages, cleaner, perf, ...)
│       └── charts.py       # zaman serisi grafiği
├── packaging/aur/          # AUR PKGBUILD, .SRCINFO, README
├── scripts/check.sh        # sözdizimi + sürüm + ruff + pytest + CLI doğrulaması
├── tests/                  # pytest + pytest-qt (176 test; v0.5.0 akışları dâhil)
└── README.md
```

## Yol haritası / geliştirme fikirleri

- **Otomatik güncelleme**: `--check-update` ve opt-in denetim eklendi; ileride tek tıkla indirme/kurulum.
- **Ek oyunlar ve platformlar**: Lutris/Heroic/Epic kütüphaneleri, 20+ oyun; ProtonDB/PCGamingWiki
  verilerini çevrim içi tazeleme ve önbellekleme.
- **CLI modu**: `abrek-optimizer status|apply|profile` komutları; sistem durumunu JSON raporlama.
- **Paketleme**: GitHub Actions ile `.pkg.tar.zst`, `.deb`, `.rpm` ve AppImage üretimi; AUR paketi
  `packaging/aur/` altında hazır (yayın öncesi checksum güncellenir).
- **Yedekleme & profil paylaşımı**: oyun profillerini JSON içe/dışa aktarma, tam sistem yedeği.
- **Tepsi simgesi**: hızlı Oyun Modu anahtarı ve anlık sıcaklık/FPS göstergesi.
- **MangoHud/Gamescope yapılandırma düzenleyicisi**: hazır şablonlar ve önizleme.
- **Benchmark karşılaştırma**: önce/sonra skor geçmişi ve grafik.
- **Ek diller**: arayüz çevirileri için dil paketi altyapısı (Almanca, Rusça...).
- **Erişilebilirlik**: yüksek DPI testleri, ekran okuyucu etiketleri, klavye ile tam gezinme.

## Lisans

Kişisel kullanım. İstediğiniz gibi değiştirin.
