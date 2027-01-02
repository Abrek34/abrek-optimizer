# Değişiklik Günlüğü

## [0.6.2] — Arka plan işleri, dışa aktarma, süreç dışı gözetmen ve İngilizce durum mesajları (2027-01-01)

### Eklenenler

- **Süreç dışı oturum gözetmeni** (`src/oyunmodu/supervisor.rs`, `src/main.rs`):
  GUI açılışta kendisini izleyen ayrı oturumlu bir `--session-watchdog <pid>`
  yardımcı süreci başlatır. GUI `SIGKILL` ile öldürülür veya çökerse yardımcı süreç
  sahipsiz (`stale`) IRQ oturumlarını `restore_session_with` ve `privops` üzerinden
  kayıtlı eski değerlerine geri almaya çalışır. Başarısız geri alma oturumu etkin
  bırakır, hata notu düşer ve `abrek.log`'a yazar; Oturumlar sekmesinden veya
  `oyunmodu geri-al --oturum <kimlik> --uygula` ile tekrar denenebilir. PID'siz elle
  açılmış oturumlara ve etkin oturumlara dokunulmaz.
- **Ana pencerede tek yuvalı arka plan işleri** (`src/ui/bg.rs`, `src/ui/bg_ops.rs`):
  paket kaldırma, bağımlılık sorgusu (`why depends`), otomatik kaldırma, paket
  önbelleği temizliği, servis aç/kapat, güç profili, profil uygulama, oyun tweak'leri,
  öneriler, temizlik, snapshot geri yükleme, son işlemi geri alma ve tüm root
  işlemleri arka plan iş parçacığında çalışır. Aynı anda tek iş çalışır; alt çubukta
  etiket + süre gösterilir, iş sürerken kapatma isteği `CancelClose` ile ertelenir.
  Sonuçlar `poll_bg` → `apply_bg_outcome` ile ana iş parçacığında uygulanır.
- **Dışa aktarma**: Sistem Analizi raporu (`open_discovery_export`, `sistem-analizi.<uzantı>`)
  ve tek log analizi (`analyze_stats`, `<log>-analiz.<uzantı>`) metin/JSON görünümüyle
  `Raporu dışa aktar...` penceresinden kaydedilebilir.
- **Dosya seçici açma kipinde manuel giriş**: `Dosya adı veya yolu:` alanı ve `Seç`
  düğmesi/Enter; göreli ad, mutlak yol, `~/` genişletme, dizine geçme, CSV filtresi,
  bulunamayan dosya ve dizin hataları.
- **İngilizce modda dinamik durum mesajları**: `i18n::tr_with` yer tutucu desteğiyle ana
  pencere ve oyunmodu panellerindeki durum, ilerleme, geçmiş açıklaması ve hata
  mesajları çevrilir; geçmişteki kanonik Türkçe işlem adları korunur. Sözlüğe bu
  sürümde kullanılan tüm anahtarlar eklendi.

### Güvenlik, geri alma ve öneri kapsamı düzeltmeleri

- **Öneri kapsamı ve yeniden başlatma davranışı** (`core::gameopt::models`,
  `core::gameopt::recommendations`, `ui::main_window`): `Recommendation` artık
  `RecommendationScope` (`Session` / `Persistent` / `Info`) taşır; her önerinin
  açıklamasında oturumluk ayarın yeniden başlatmada sıfırlanacağı, kalıcı ayarın
  yapılandırmaya yazılıp yeniden başlatmada korunacağı açıkça yazar. Öneriler
  sekmesinde kapsam rozeti, ayrı `Oturumluk önerileri uygula` / `Kalıcı önerileri
  uygula` düğmeleri ve komutu olan her kartta yalnızca o öneriyi uygulayan
  `Bu öneriyi uygula` düğmesi bulunur; Özet sekmesi oturumluk/kalıcı/bilgi
  sayılarını gösterir.
  Öneri uygulama işi artık snapshot zorunlu çalışır (`run_recommendations_job`);
  snapshot alınamazsa hiçbir komut çalışmaz. Sekmelerdeki hızlı sistem ayarı
  düğmeleri (governor, EPP, güç profili, swappiness, THP, BBR, max_map_count,
  AMD GPU, scx, KWin, zram, PipeWire RT gibi) da snapshot zorunlu
  `run_system_plan_job` akışına alındı; başarısızlıkta snapshot geri yüklenir.
  Yalnızca kullanıcı komutu taşıyan hızlı düğmeler (NVIDIA PowerMizer, KWin
  kwinrc komutları, shader cache ortam dosyası) boş `ops` nedeniyle
  çalışmıyordu; artık argv üzerinden yürütülür (KWin snapshot kapsamlı, diğerleri
  doğrudan kullanıcı komutu). Paket kurulumu ve shader cache ortamı dosyası
  snapshot kapsamı dışındadır. PPD profili açıklaması servis etkinken profilin
  kendi durum dosyasında korunduğunu belirtir.
- **Ayrıcalıklı komutlarda zaman aşımı ve süreç grubu** (`core::privops`): çocuk süreç
  kendi süreç grubunda (`setpgid`) başlatılır; zaman aşımında/hatada grup ve doğrudan
  çocuk `SIGKILL` ile sonlandırılır, stdin/stdout/stderr okuyucu iş parçacıkları
  birleştirilir, sonuç kodu 124 döner ve sonrasında sahte yardımcı yan etki üretemez.
- **Bekleyen oyun oturumu kaydı** (`core::gamewrap`): `pending-game-session.json` aynı
  dizinde geçici dosya + `fsync` + `rename` + dizin `fsync` ile atomik yazılır.
  Yazma başarısız olursa snapshot silinir ve ayarlar uygulanmadan oyun başlatılır.
  Bozuk/okunamayan JSON veya snapshot'ı bulunamayan kayıt silinmez; `failed` durumuyla
  korunur ve kullanıcıya bildirilir. Uygulama sonrası `applied_changed` güncellenir.
- **Yönetilen yapılandırmalarda yedeksiz ezme düzeltmesi** (`assets/privhelper.py`,
  `core::snapshot`, `core::gameopt::commands`): yönetilen dosyalar (`scx_loader`,
  `zram_generator`, `pipewire_rt`) atomik yazılır, sembolik bağlantı hedefleri
  reddedilir ve önceki içerik/yokluk durumu
  `/var/lib/abrek-optimizer/config-backups/<id>.json` altına yedeklenir. Yeni
  `config_restore`, `scx_restart` ve `scx_stop` işlemleri eklendi. Snapshot yönetilen
  dosyaların içeriğini/var-yok durumunu ve `scx_loader.service` etkinlik durumunu
  (`scx_loader_enabled`) kaydeder; geri yükleme dosyaları birebir geri yazar, servis
  etkinliğini korur, eski snapshot'larda (`config_captured=false`) dosyalara dokunmaz.
  `ABREK_ETC_ROOT` ile test/fikstür kökü desteklenir.
- **scx, sysctl ve zram yazma güvenliği** (`assets/privhelper.py`): `scx_set` öncesi
  çekirdek `sched_ext` desteği (`/sys/kernel/sched_ext`) ve scheduler ikilisi doğrulanır;
  servis başlatma veya scheduler yükleme doğrulaması başarısız olursa önceki
  yapılandırma ile servis aktif/etkin durumu geri getirilir. `scx_restart`/`scx_stop`
  isteğe bağlı `enabled` alanıyla servis etkinliğini korur. `sysctl` ve
  `sysctl_restore_files` okuma hatasını dosya yokluğu saymaz, atomik yazar ve yazma/
  uygulama hatasında önceki dosya ve runtime değerlerini geri getirir. `zram_setup`
  hata verirse önceki `zram-generator.conf` geri yazılır.
- **`/tmp` temizliği** (`assets/privhelper.py`): `find` sıfırdan farklı çıkış koduyla
  dönerse sessiz başarı yerine kısmi temizlik hatası (`kod N`, hata çıktısı) bildirilir.
- **Bilinen sınırlama**: snapshot geri yükleme zram-generator ve PipeWire
  yapılandırmasını birebir geri yazar; çalışan zram aygıtı bir sonraki yeniden
  başlatmada eski yapılandırmayla oluşur, kullanıcının `audio` grup üyeliği ses erişimini
  bozmamak için geri alınmaz.

### Testler

- `supervisor` testleri sahipsiz oturumların seçilip geri alınmasını, etkin/elle
  oturumların korunmasını, başarısız geri almanın oturumu etkin bırakıp tekrar
  denenebilmesini doğrular.
- `main_window` testleri `BgOutcome` alanlarının uygulanmasını, yanlış boyut listesinin
  yok sayılmasını, ikinci arka plan işinin reddedilmesini ve sonuçların `poll_bg` ile
  uygulanmasını; `i18n` testi İngilizce sözlük çevirisi ve yer tutucu doldurmayı;
  `oyunmodu_panels` testleri Sistem Analizi dışa aktarma penceresini ve tek log analizi
  metin/JSON + dışa aktarma akışını; `file_dialog` testleri açma kipinde ad/yol/`~/`
  çözümleme ve dizine geçmeyi sınar.
- Arka plan `bg_ops` testleri adım sırası, ilk hatada durma + geri alma, snapshot
  zorunluluğu, servis hatalarında devam etme ve temizlik sonuçlarını kapsar.
- `core::privops` testleri zaman aşımında süreç grubunun sonlandırılmasını ve sonuç
  kodu 124'ü; `core::gamewrap` testleri atomik kayıt yazımını, yazma hatasında
  ayarların uygulanmamasını ve bozuk/okunamayan/snapshot'sız kurtarma kaydının
  korunmasını; `core::snapshot` testleri yönetilen yapılandırmaların fikstür kökünden
  birebir yakalanıp geri yüklenmesini ve `scx_loader_enabled` davranışını;
  `core::gameopt::recommendations` testleri her önerinin kapsamını ve yeniden başlatma
  davranışını, kapsam bazlı komut filtresini sınar.
- `tests/test_privhelper.py` testleri yönetilen yapılandırma yedeği ve birebir geri
  yükleme, sembolik bağlantı reddi, başarısız atomik yazmada eski dosyanın korunması,
  `scx_set` ön doğrulaması ve başarısızlıkta yapılandırma/servis geri alma,
  `scx_restart`/`scx_stop` etkinlik durumu, sysctl okuma/yazma hatasında geri alma ve
  `/tmp` kısmi temizlik hatasını kapsar.

## [0.6.1] — GUI komut sarmalama, canlı çıktı, dosya seçici ve kapatma koruması (2027-01-01)

### Eklenenler

- **Yakalanan çıktılı, iptal edilebilir süreç yürütücü** (`src/oyunmodu/procrun.rs`):
  `run_captured(argv, cancel, tick_interval, on_line, on_tick)` stdout/stderr'i ayrı
  okuyucu iş parçacıklarıyla satır satır yakalar, çocuğu kendi süreç grubunda
  (`setpgid`) başlatır, iptalde gruba önce `SIGTERM` sonra 2 saniye içinde
  sonlanmazsa `SIGKILL` gönderir ve sessiz komutta bile periyodik tick çağrısı yapar.
  Kabuk yorumu yoktur; root kullanmaz. Birim testleri yakalama, çıkış kodu, süreç
  grubu iptali, önceden iptal/geçersiz argv ve sessizlikte tick'i kapsar.
- **Dosya açma/kaydetme penceresi** (`src/ui/file_dialog.rs`): harici bağımlılık
  olmadan egui içinde dizin gezinme, üst dizin/ev/git, gizli dosyaları gösterme, CSV
  filtresi (MangoHud CSV seçimi), sembolik bağlantı hedeflerini listeleme ve kaydetme
  kipinde dosya adı doğrulama. `write_export_file` geçici dosya + `rename` ile atomik
  yazar; var olan dosya/bağlantı için açık üzerine yazma onayı ister ve hedef dizini
  doğrular.
- **GUI — Kıyaslama**: koşu ekleme ve tek log analizi için `Gözat...` CSV seçici;
  ön/doğrulama raporu için `Raporu dışa aktar...` (metin/JSON, önerilen dosya adı
  `<tur>-rapor.<uzantı>`).
- **GUI — Gözlem**: isteğe bağlı gözlemlenecek komut alanı; komut verilirse süre yok
  sayılır, örnekleme `procrun` tick geri çağrısıyla komut bitene kadar sürer, komut
  çıktısı canlı gösterilir, `Durdur` komutu sonlandırır ve çıkış kodu rapora işlenir.
  Rapor `Raporu dışa aktar...` ile dosyaya kaydedilebilir.
- **GUI — CPU İzolasyonu**: komut çıktısı canlı gösterilir; `Durdur` düğmesi çalışan
  komut grubunu sonlandırır ve mesaj/geçmiş buna göre güncellenir.
- **GUI — IRQ Yönlendirme**: uygulama arka plan iş parçacığına taşındı (`pkexec` onayı
  sırasında arayüz yanıt verir). İsteğe bağlı sarmalanacak komut verilirse değişiklikler
  komut boyunca etkin kalır; komut normal çıkışta, başlatma hatasında veya
  `Durdur ve geri al` ile otomatik geri alınır, çıktı canlı gösterilir. Komut yoksa
  mevcut elle geri alma davranışı korunur. Yeni oturum Oturumlar sekmesinde seçilir ve
  oturum durumu yenilenir.
- **GUI — Oturumlar**: root geri alma arka plan iş parçacığına taşındı; `pkexec` onayı
  sırasında arayüz yanıt verir, ilerleme göstergesi ve durum mesajı gösterilir.
- **Kapatma koruması**: root işlemi, oturum geri alma veya sarmalanan komut sürerken
  pencere kapatma isteği `CancelClose` ile ertelenir; çalışan komutlara durma isteği
  gönderilir ve geri alma tamamlanınca kapatma yeniden denenebilir.
- Yeni arayüz metinleri için Türkçe/İngilizce sözlük girdileri eklendi; sürüm 0.6.1.

### Testler

- `ui::file_dialog` testleri: atomik yazma ve üzerine yazma koruması, CSV filtresi ve
  sembolik bağlantı listeleme, dosya adı temizleme/doğrulama.
- `ui::oyunmodu_panels` testleri: sahte runner ile arka plan oturum geri alma;
  sarmalanmış gözlem komutunun yakalanan çıktısı ve çıkış kodu (süre alanı geçersizken
  bile); izolasyon canlı çıktısı, `Durdur` ve kapatma isteğiyle süreç grubu
  sonlandırma; sarmalanmış IRQ komutunun normal çıkışta ve iptalde otomatik geri
  alınması (uygulama + geri alma işlemleri ve oturum durumu doğrulanır); kapatma
  sırasında IRQ uygulamasının iptal işaretlenmesi; dışa aktarma penceresinin başsız
  çizimi.

## [0.6.0] — P0 düzeltmeleri + oyunmodu 1., 2., 4., 5. ve 6. aşamalar (2027-01-01)

### Eklenenler

- **GUI — Oyun Modu panelleri (1., 2., 4., 5. ve 6. aşamalar)**
  (`src/ui/oyunmodu_panels.rs`, `src/ui/main_window.rs`, `src/i18n.rs`):
  - **Kıyaslama (1. aşama)**: tur listesi/ayrıntısı, yeni tur başlatma (meta veri +
    sürüm girişleri), koşu ekleme (temel/aday, MangoHud CSV yolu), ön/doğrulama raporu
    oluşturma (metin/JSON görünümü, nihai karar ve gerekçeler) ve tek log analizi.
    Ağır işler (tur başlatma, koşu ekleme, rapor, analiz) arka plan iş parçacığında
    çalışır; arayüz beklemez, iş sırasında 200 ms'de bir yeniden çizilir.
  - **Oturumlar (2. aşama)**: oturum listesi, etkin durum (`etkin` / `sahipsiz` /
    `geri alındı` / `başarısız`), değişiklikler ve geri yazılacak eski değerler, root
    yardımcısına gidecek geri alma JSON'u; root geri alma yalnızca onay kutusu
    işaretlendikten sonra `privops` üzerinden çalışır ve geçmişe kaydedilir.
  - **Gözlem (4. aşama)**: aralık/süre/etiket/arşiv seçenekleriyle salt okunur örnekleme,
    ilerleme göstergesi, `Durdur` ile iptal (50 ms dilimlerle duyarlı), metin/JSON
    rapor görünümü ve isteğe bağlı arşivleme. Sarmalanan komutla gözlem için CLI
    yönlendirmesi gösterilir.
  - **CPU İzolasyonu (5. aşama)**: CPU listesi (boş = otomatik) ve tırnaklı komut
    satırı (`split_command_line`, kabuk yok) ile plan oluşturma; plan uygulanabilirse
    arka plan iş parçacığında `systemd-run --user --scope` ile çalıştırma ve çıkış kodu.
  - **IRQ Yönlendirme (6. aşama)**: hedef CPU listesi, GPU IRQ veya belirli IRQ
    numaraları, paylaşımlı hat seçeneğiyle salt okunur plan; uygulama kartında root
    uyarısı, hedef/seçili hat özeti ve geri alma komutu gösterilir; yalnızca onay
    kutusu işaretlenince oturum kaydedilip `irq_affinity` işlemleri uygulanır.
  - Tüm yeni metinler için Türkçe/İngilizce sözlük girdileri eklendi; yeni ikon
    gerektirmeyen sade egui bileşenleri kullanıldı.
- **Gözetmen sinyal testi** (`tests/watchdog_signal.rs`, `[[test]] harness = false`):
  kendini yardımcı kip ortam değişkenleriyle yeniden başlatan tek iş parçacıklı özel
  test ikilisi; `SIGTERM`, `SIGINT` ve `SIGHUP` için ayrı ayrı çocuk sürecin
  sonlandığını, geri almanın **tam bir kez** çalıştığını ve sarmalayıcının sinyalle
  veya `128+sinyal` çıkış koduyla sonlandığını doğrular (`SIGTERM`/`SIGINT`/`SIGHUP`).
- `oyunmodu::isolate::split_command_line`: POSIX benzeri boşluk/tırnak/kaçış
  ayrıştırması (kabuk genişletmesi yok; NUL, dengelenmemiş tırnak ve sonda kaçış
  reddedilir); GUI komut satırı girişi ve birim testi eklendi.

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
    uca CLI testleri.

- **oyunmodu 2. aşama — oturum, geri alma ve gözetmen** (`src/oyunmodu/session.rs`,
  `src/oyunmodu/watchdog.rs`, `src/bin/oyunmodu.rs`):
  - Oturumlar `$ABREK_STATE_DIR/oyunmodu/sessions/<kimlik>.json` altında atomik olarak
    saklanır (`active`/`restored`/`failed`); her değişiklik türü (`irq_affinity`) eski ve
    yeni değerleri (IRQ numarası, etiket, eski/yeni CPU listesi) taşır. Oturum kimliği
    katı biçimde doğrulanır (yol geçişi reddedilir).
  - `oyunmodu oturum listele [--json]` ve `oyunmodu oturum goster --oturum <kimlik> [--json]`
    salt okunurdur; `active` oturumun sahibi PID yaşamıyorsa etkin durum `stale`
    ("sahipsiz/çökük (geri alma bekliyor)") olarak raporlanır.
  - `oyunmodu geri-al --oturum <kimlik>` yalnızca planı gösterir (sahibi yaşayan oturum
    için uyarır); `--uygula` eski değerleri privhelper `irq_affinity` işlemiyle geri yazar,
    oturumu `restored` yapar; geri alma başarısız olursa oturum `active` kalır ve not
    düşülür. `restored`/`failed` oturumlar root çağrılmadan reddedilir.
  - Gözetmen (`watchdog`): geçici değişiklik uygulanmış komutlarda ana iş parçacığında
    `SIGINT`/`SIGTERM`/`SIGHUP` engellenir; ayrı iş parçacığı `sigtimedwait` ile sinyali
    yakalar, çocuk sürece iletir, `RestoreOnce` ile geri almayı **tam bir kez** çalıştırır
    ve sinyali varsayılan davranışla yeniden yükseltir. Normal çıkış/hata durumunda da
    geri alma çalışır. Komut gözetmen iş parçacığından önce başlatılır (PID yarışı yok).
- **oyunmodu 4. aşama — salt okunur gözlem (`olc`)** (`src/oyunmodu/monitor.rs`):
  - `/proc/stat`, `/proc/pressure/*`, `/proc/meminfo`, `/proc/loadavg`,
    `/proc/interrupts` ve isteğe bağlı `/sys` cpufreq/sıcaklık kaynaklarından örnekleme;
    metin ve JSON raporu, ağırlıklı ortalamalar, PSI duraklama oranları ve IRQ hızı
    sıralaması. Eksik kaynaklar sessizce atlanmaz, `—` olarak raporlanır.
  - `--sure`, `--aralik-ms`, `--json`, `--kaydet`, `--etiket` ve sarmalanan komut:
    komutun çıkış kodu korunur, `--json` modunda komutun stdout'u stderr'e yönlendirilir;
    `--kaydet` raporu `$ABREK_STATE_DIR/oyunmodu/monitor/` altına arşivler.
- **oyunmodu 5. aşama — geçici CPU izolasyonu (`run`)** (`src/oyunmodu/isolate.rs`):
  - Komut normal kullanıcı olarak geçici `systemd-run --user --scope --quiet --collect
    --unit=... -p AllowedCPUs=<liste> -- <komut>` kapsamında çalışır; root yoktur, kalıcı
    birim/ayar yazılmaz, çıkış kodu korunur.
  - CPU seçimi `/sys` topolojisinden: hibrit CPU'da P çekirdekleri, homojen CPU'da
    fiziksel çekirdeklerin yarısı; SMT kardeşleri otomatik modda birlikte tutulur, açık
    listede ayrılırsa uyarı verilir. `--plan [--json]`, `--cpular`; cgroup v2 + `cpuset`
    + systemd ≥ 252 yoksa plan `applicable: false` olur ve çalıştırma reddedilir.
- **oyunmodu 6. aşama — IRQ CPU yönlendirme (`irq planla|uygula`)** (`src/oyunmodu/irqroute.rs`):
  - `planla`: `/proc/interrupts`, `/proc/irq/<N>/smp_affinity_list` ve `/sys` üzerinden
    salt okunur plan; `--cpular` hedefi, `--gpu` (varsayılan) veya tekrarlanabilir
    `--hat <IRQ>` (birbiriyle çelişirse reddedilir); paylaşımlı IRQ hatları varsayılan
    olarak atlanır, `--paylasimli` ile dahil edilir.
  - `uygula`: `--uygula` olmadan yalnızca plan; `--uygula` ile önce oturum kaydedilir,
    sonra `irq_affinity` işlemleri uygulanır. Uygulama hatasında otomatik geri alınır;
    komut sarmalanmışsa gözetmen altında çalışır ve çıkışta/sinyalde geri alınır, komut
    yoksa oturum sahipsiz `active` kalır ve elle `geri-al --uygula` bekler.
- **`assets/privhelper.py` — `irq_affinity` işlemi**: IRQ (1–65535) ve kanonik CPU listesi
  doğrulaması (boşluksuz, sınırlı uzunluk/aralık/toplam, yalnızca çevrimiçi CPU'lar),
  `/proc/irq/<N>/smp_affinity_list` için sembolik bağlantı/eksik dosya reddi ve
  fail-closed toplu doğrulama. Python testleri: `tests/test_privhelper.py` (sahte
  `/proc` + `/sys` dosya sistemiyle 13 test; gerçek sistem dosyalarına yazılmaz).
- Testler: `session`/`watchdog`/`monitor`/`isolate`/`irqroute` ve GUI panel
  yardımcıları için yeni birim testleri, `tests/cli.rs` içinde yeni komutlar için uçtan
  uca testler ve `tests/watchdog_signal.rs` gözetmen sinyal testi (toplam 162 birim +
  13 CLI + 1 gözetmen sinyal ikilisi + 13 Python testi). GUI panel testi, gerçek pencere
  açmadan egui `Context` ile beş paneli çizer; geçici durum dizininde fikstür oturumu
  listeler, 4. aşama gözlem iş parçacığını çalıştırıp raporu arşivler ve geçersiz
  plan girdilerinin hata mesajına dönüştüğünü doğrular.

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
- `oyunmodu::topology::parse_cpu_list_strict`: kullanıcı CPU listeleri artık
  `privhelper.py` ile aynı katı kurallarla doğrulanır (boşluk/kontrol karakteri yok,
  artan aralıklar, en fazla 128 karakter, 4096 aralıklı, 8192 CPU, en büyük kimlik
  65535; yinelenenler küme olarak sayılır). IRQ dosyalarından okunan değerlerde yalnızca
  dosya uçlarındaki satır sonu kırpılır.
- CLI çıktı ayrımı: `run` komut çalıştırırken plan stderr'e yazılır (komutun stdout'u
  temiz kalır); `irq uygula --uygula` JSON modunda veya komut sarmalarken planı stderr'e
  yazar; `irq uygula --json` (dry-run) `--uygula` gereksinimini stderr'de hatırlatır.
- `scripts/check.sh` ve CI: `--locked` fmt/clippy/test/build, kabuk sözdizimi,
  `tests/test_privhelper.py` (Python, `PYTHONDONTWRITEBYTECODE=1`), yardımcı
  çalıştırılabilirlik kontrolü ve `kesif`, `analiz`, `oturum listele`, `olc`,
  `run --plan`, `irq planla` duman testleri (geçici `ABREK_STATE_DIR` ile).
- `.gitignore`: `__pycache__/` ve `*.pyc` eklendi.
- `README.md`: 2., 4., 5. ve 6. aşama komutları, gözetmen/geri alma davranışı, durum
  dizinleri, `irq_affinity` yardımcı işlemi, modül haritası ve test notları.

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
