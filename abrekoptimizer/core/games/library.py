"""Küratörlü oyun profili kütüphanesi.

Her profil; Steam AppID, çalışma modu (yerel/Proton), önerilen başlatma seçenekleri,
hazır reçeteler, sistem tweak'leri, donanım kademesine göre grafik ayarları, ipuçları,
bilinen sorunlar, Proton notları ve kaynak bağlantıları içerir.

Kaynaklar: ProtonDB, Proton GitHub sorun takibi, PCGamingWiki, CachyOS/Arch wiki ve
topluluk rehberleri (Aralık 2026 itibarıyla güncel).
"""
from __future__ import annotations

from .models import GameProfile, GraphicsSetting, LaunchConfig, LaunchPreset

# Ortak kaynaklar
_ARCH_GAMING = ("Arch Wiki — Gaming", "https://wiki.archlinux.org/title/Gaming")
_CACHYOS_WIKI = ("CachyOS Wiki — Gaming", "https://wiki.cachyos.org/")

# Yaygın kullanılan tweak setleri
_TWEAK_FPS = (
    "cpu_performance", "epp_performance", "scx_bpfland", "bbr", "zram", "swappiness",
    "thp_madvise", "kwin_tearing", "gamemode", "mangohud", "game_performance",
    "shader_cache_size", "nvidia_max_perf", "amd_gpu_perf",
)
_TWEAK_HEAVY = (
    "max_map_count", "cpu_performance", "epp_performance", "scx_bpfland", "bbr", "zram",
    "swappiness", "thp_madvise", "kwin_tearing", "gamemode", "mangohud",
    "game_performance", "shader_cache_size", "nvidia_max_perf", "amd_gpu_perf",
    "pipewire_rt", "proton_cachyos",
)


def _gs(setting: str, value: str, why: str, tier: str = "all") -> GraphicsSetting:
    return GraphicsSetting(setting=setting, value=value, why=why, tier=tier)


GAMES: tuple[GameProfile, ...] = (
    # ------------------------------------------------------------------ CS2
    GameProfile(
        id="cs2",
        name="Counter-Strike 2",
        steam_appid=730,
        mode="native",
        accent="#f59e0b",
        tags=("fps", "rekabetçi", "multiplayer"),
        summary=(
            "Source 2 motoru, Linux'ta yerel sürüm. Rekabetçi FPS için hedef en düşük girdi "
            "gecikmesi ve kararlı kare süresi (frametime). Yerel çalıştırın; Proton'a zorlamayın."
        ),
        tweak_ids=(
            "cpu_performance", "epp_performance", "scx_bpfland", "bbr", "kwin_tearing",
            "gamemode", "mangohud", "game_performance", "shader_cache_size",
            "nvidia_max_perf", "amd_gpu_perf",
        ),
        launch=LaunchConfig(
            env=(("SDL_VIDEODRIVER", "wayland"),),
            wrappers=("gamemoderun",),
            game_args=("-nojoy", "-novid", "-console", "+fps_max", "0"),
        ),
        launch_presets=(
            LaunchPreset(
                "CachyOS game-performance + MangoHud",
                "game-performance PPD'yi performance yapar; MangoHud frametime grafiği açar.",
                "game-performance mangohud %command% -nojoy -novid -console +fps_max 0",
            ),
            LaunchPreset(
                "AMD: -noreflex ile",
                "AMD kartlarda gölgelendirici önbelleği stutter'ını azaltabilir.",
                "SDL_VIDEODRIVER=wayland gamemoderun %command% -nojoy -novid -console -noreflex +fps_max 0",
            ),
            LaunchPreset(
                "4:3 Stretch (gamescope, 1280x960 → 1920x1080)",
                "Rakip modeli geniş görünür. Kendi çözünürlüklerinizi -w/-h/-W/-H ile değiştirin.",
                "gamemoderun gamescope -w 1280 -h 960 -W 1920 -H 1080 -f -S stretch --force-grab-cursor -- %command% -nojoy -novid -console",
            ),
            LaunchPreset(
                "MangoHud + gamescope",
                "MangoHud gamescope içine --mangoapp ile enjekte edilir; en düşük gecikmeli tam ekran.",
                "SDL_VIDEODRIVER=wayland gamemoderun gamescope -f --mangoapp -- %command% -nojoy -novid -console +fps_max 0",
            ),
            LaunchPreset(
                "Overlay'siz (LD_PRELOAD temiz)",
                "Steam/Discord overlay'i devre dışı kalır; bazı sistemlerde stutter azalır.",
                "LD_PRELOAD=\"\" SDL_VIDEODRIVER=wayland gamemoderun %command% -nojoy -novid -console +fps_max 0",
            ),
            LaunchPreset(
                "X11 oturumu (Wayland sorunları için)",
                "Wayland'de fare/alt-tab sorunu yaşarsanız SDL_VIDEODRIVER'ı kaldırın.",
                "gamemoderun %command% -nojoy -novid -console +fps_max 0",
            ),
        ),
        graphics=(
            _gs("Gelişmiş Video — Boost Player Contrast", "Açık",
                "Rakip siluetleri daha okunur; FPS maliyeti yok."),
            _gs("Dikey Eşitleme (V-Sync)", "Kapalı",
                "Girdi gecikmesini düşürür; yırtılma için KWin AllowTearing + VRR kullanın."),
            _gs("NVIDIA Reflex Low Latency", "Enabled + Boost (AMD: Anti-Lag 2 / Açık)",
                "GPU kuyruğunu kısaltır; rekabette en etkili gecikme ayarlarından biri."),
            _gs("MSAA", "Kapalı (veya 2x MSAA)",
                "Rekabette netlik için kapalı; kenar yumuşatma için CMAA2 kullanın."),
            _gs("Global Shadow Quality", "Orta",
                "Yüksek gölgeler GPU'yu gereksiz yorar; Orta rekabette yeterli."),
            _gs("Dynamic Shadows", "Tümü (FPS düşükse Güneş)",
                "Rakip gölgelerini görmek avantaj sağlar; darboğazda 'Güneş'e alın."),
            _gs("Model / Texture Detail", "Düşük",
                "Uzağı görmeyi etkilemeden GPU yükünü azaltır."),
            _gs("Texture Filtering", "Bilinear",
                "Hafif ve yeterli; Anisotropic ek maliyet getirir."),
            _gs("Shader Detail", "Düşük",
                "Gölgelendirici yükünü ve FPS dalgalanmasını azaltır."),
            _gs("Particle Detail", "Düşük",
                "Sis/duman içinde FPS düşüşünü engeller."),
            _gs("Ambient Occlusion", "Kapalı",
                "Görsel etki küçük, GPU maliyeti yüksek."),
            _gs("HDR", "Performans (veya Kalite)",
                "Performans modu daha düşük gecikme verir."),
            _gs("FidelityFX Super Resolution", "Kapalı (veya Dengeli)",
                "Rekabette doğal çözünürlük tercih edilir; düşük GPU'da Dengeli kullanın."),
            _gs("FPS_MAX", "0 (sınırsız) veya 400",
                "Yüksek ve sabit FPS. Maç içinde değiştirilemez (Ağustos 2025'ten beri); başlatma seçeneğine ekleyin."),
        ),
        tips=(
            "CS2 Linux'ta yereldir; Steam → Özellikler → Uyumluluk'ta Proton zorlamayın — performans kaybı olur.",
            "4:3 stretched için gamescope reçetesi hazır; alternatif olarak sürücü panelinden GPU ölçekleme açılabilir.",
            "AMD'de -noreflex gölgelendirici stutter'ını azaltabilir; NVIDIA'da Reflex açık kalsın.",
            "MangoHud'da frametime grafiğini açın: mikro-stutter'ları en net gösteren ölçüttür.",
            "Rekabetçi oyunda 'game-performance' veya 'gamemoderun'dan birini kullanın; ikisini birlikte eklemek gereksizdir.",
        ),
        known_issues=(
            "Ağustos 2025'ten beri fps_max maç içinde değiştirilemiyor; başlatma seçeneklerine eklenmeli.",
            "Wayland'de fare yakalama/ivme sorunları görülebilir: SDL_VIDEODRIVER=wayland ekleyin ya da kaldırıp X11 deneyin.",
        ),
        proton_notes="Proton gerekmez. CS2'nin yerel Linux sürümü kullanılmalıdır; Proton'a zorlamak önerilmez.",
        sources=(
            ("Steam — Counter-Strike 2", "https://store.steampowered.com/app/730/"),
            ("ProtonDB — CS2", "https://www.protondb.com/app/730"),
            ("CSDB.gg — CS2 ayarları", "https://csdb.gg/"),
            ("launchoptions.dev", "https://www.launchoptions.dev/"),
            _ARCH_GAMING,
        ),
    ),
    # ------------------------------------------------------- Hogwarts Legacy
    GameProfile(
        id="hogwarts-legacy",
        name="Hogwarts Legacy",
        steam_appid=990080,
        mode="proton",
        accent="#a78bfa",
        tags=("rpg", "açık dünya", "dx12"),
        summary=(
            "Unreal Engine 4 + DX12; Proton'da VKD3D yükü ağır. Uzun oturumlarda harita "
            "geçişi çökmeleri (vm.max_map_count) ve shader stutter'ı en bilinen sorunlardır."
        ),
        tweak_ids=(
            "max_map_count", "cpu_performance", "epp_performance", "bbr", "zram",
            "swappiness", "thp_madvise", "kwin_tearing", "gamemode", "mangohud",
            "shader_cache_size", "nvidia_max_perf", "amd_gpu_perf", "pipewire_rt",
            "proton_cachyos",
        ),
        launch=LaunchConfig(
            env=(("PROTON_ENABLE_WAYLAND", "1"),),
            wrappers=("gamemoderun",),
        ),
        launch_presets=(
            LaunchPreset(
                "VKD3D pipeline cache + GameMode",
                "Pipeline kütüphanesini diske önbellekler; ilk bölgelerden sonra stutter azalır.",
                "VKD3D_CONFIG=pipeline_library_app_cache PROTON_ENABLE_WAYLAND=1 gamemoderun mangohud %command%",
            ),
            LaunchPreset(
                "Proton 11 stutter düzeltmesi (NTSync kapalı)",
                "Yeni Proton'larda NTSync bazı sistemlerde stutter yapıyor; kapatarak deneyin.",
                "PROTON_NO_NTSYNC=1 PROTON_ENABLE_WAYLAND=1 gamemoderun %command%",
            ),
            LaunchPreset(
                "X11 (Wayland siyah ekran/çökme)",
                "Wayland'de sorun yaşarsanız Wayland bayrağını kaldırıp X11 ile başlatın.",
                "SDL_VIDEODRIVER=x11 gamemoderun %command%",
            ),
            LaunchPreset(
                "MangoHud + VKD3D cache",
                "FPS/frametime izleme ile birlikte pipeline önbelleği.",
                "PROTON_ENABLE_WAYLAND=1 VKD3D_CONFIG=pipeline_library_app_cache gamemoderun mangohud %command%",
            ),
        ),
        graphics=(
            _gs("Yükseltme (Upscaler)", "DLSS / FSR 2 — Kalite",
                "Kalite modu native'e yakın görüntü verir; ağır sahnelerde FPS'i korur."),
            _gs("Frame Generation", "Kapalı (60 FPS altında) / Açık (60+ Hz)",
                "Taban FPS düşükken kare üretimi gecikmeyi artırır."),
            _gs("Dikey Eşitleme (V-Sync)", "Kapalı",
                "Gecikmeyi düşürür; VRR + KWin AllowTearing tercih edin."),
            _gs("Ray Tracing", "Kapalı",
                "Proton/VKD3D'de RT maliyeti çok yüksek; kare hızını yarıya indirebilir."),
            _gs("Doku Kalitesi", "Orta", "6 GB VRAM'de takılmayı önler.", "low"),
            _gs("Doku Kalitesi", "Yüksek", "8 GB VRAM için dengeli.", "mid"),
            _gs("Doku Kalitesi", "Ultra", "12 GB+ VRAM'de net fark yaratır.", "high"),
            _gs("Gölgeler", "Orta", "Düşük-Orta arası görsel fark az; GPU kazancı yüksek.", "low"),
            _gs("Gölgeler", "Yüksek", "Orta-Yüksek arası dengeli.", "mid"),
            _gs("Gölgeler", "Yüksek", "12 GB+ VRAM'de rahat.", "high"),
            _gs("Efektler (Effects)", "Yüksek", "Büyü efektleri oynanışı etkiler; Ultra'dan farkı küçük."),
            _gs("Saç (Hair)", "Kapalı", "Proton'da ek gölgelendirici derlemesi ve stutter kaynağı."),
            _gs("Son İşlem (Post Process)", "Orta", "6 GB VRAM için.", "low"),
            _gs("Son İşlem (Post Process)", "Yüksek", "8 GB ve üzeri için.", "mid"),
            _gs("Son İşlem (Post Process)", "Yüksek", "12 GB+ için.", "high"),
            _gs("Gökyüzü Kalitesi", "Orta", "Bulut/atmosfer maliyetini azaltır.", "low"),
            _gs("Gökyüzü Kalitesi", "Yüksek", "Dengeli görüntü.", "mid"),
            _gs("Gökyüzü Kalitesi", "Yüksek", "12 GB+ için.", "high"),
            _gs("Bitki Örtüsü Kalitesi", "Orta", "Açık dünyada GPU yükünü azaltır.", "low"),
            _gs("Bitki Örtüsü Kalitesi", "Yüksek", "Dengeli.", "mid"),
            _gs("Bitki Örtüsü Kalitesi", "Yüksek", "12 GB+ için.", "high"),
            _gs("Görüş Mesafesi", "Orta", "6 GB VRAM için.", "low"),
            _gs("Görüş Mesafesi", "Yüksek", "8 GB ve üzeri için.", "mid"),
            _gs("Görüş Mesafesi", "Yüksek", "12 GB+ için.", "high"),
            _gs("Nüfus Yoğunluğu", "Orta",
                "Hogsmeade ve Büyük Salon'da CPU yükünü azaltır."),
            _gs("Çözünürlük Ölçeği", "%100",
                "Upscaler açıkken ayrıca düşürmeyin; görüntü bozulur."),
            _gs("Hareket Bulanıklığı (Motion Blur)", "Kapalı", "Görüntü netliği + hafif GPU kazancı."),
        ),
        tips=(
            "vm.max_map_count=1048576 olmadan uzun oturum sonrası harita geçişlerinde çökme (Proton #6510) görülür; bu sekmedeki tweak'i uygulayın.",
            "'Shader önbelleğini temizle' butonu hem steamapps/shadercache/990080 hem de ProgramData/Hogwarts Legacy altındaki *.ushaderprecache dosyalarını siler.",
            "Proton-CachyOS / Proton GE önerilir. Proton 11'de NTSync stutter yaparsa PROTON_NO_NTSYNC=1 deneyin veya Proton 10 kullanın.",
            "Wayland'de PROTON_ENABLE_WAYLAND=1 genelde daha akıcıdır; siyah ekran/çökmede kaldırın.",
            "İlk açılışta shader derlemesi sırasında bekleyin; oyunu kapatıp açmak derlemeyi baştan başlatır.",
        ),
        known_issues=(
            "vm.max_map_count düşükse fast-travel ve harita geçişlerinde crash (ValveSoftware/Proton #6510).",
            "Proton güncellemesi sonrası eski shader önbelleği uyumsuz kalıp stutter yapabilir; önbelleği temizleyin.",
            "Ray Tracing açıkken VKD3D bazı sahnelerde çökebilir veya aşırı yavaşlar.",
        ),
        proton_notes=(
            "Proton-CachyOS (önerilen) / GE-Proton / Proton 10 / Experimental. VKD3D-PROTON "
            "kullanır; VKD3D_CONFIG=pipeline_library_app_cache desteklenir. 32-bit kütüphane gerekmez."
        ),
        cache_extra=(
            ("compatdata/{appid}/pfx/drive_c/ProgramData/Hogwarts Legacy", "*.ushaderprecache"),
        ),
        sources=(
            ("Proton GitHub #6510 — Hogwarts Legacy crash", "https://github.com/ValveSoftware/Proton/issues/6510"),
            ("ProtonDB — Hogwarts Legacy", "https://www.protondb.com/app/990080"),
            ("PCGamingWiki — Hogwarts Legacy", "https://www.pcgamingwiki.com/wiki/Hogwarts_Legacy"),
            ("Steam — Hogwarts Legacy", "https://store.steampowered.com/app/990080/"),
        ),
    ),
    # ------------------------------------------------------ Cyberpunk 2077
    GameProfile(
        id="cyberpunk-2077",
        name="Cyberpunk 2077",
        steam_appid=1091500,
        mode="proton",
        accent="#facc15",
        tags=("rpg", "açık dünya", "dx12", "ray tracing"),
        summary=(
            "DX12 + VKD3D-Proton. Red Engine ağır; upscaler, kalabalık yoğunluğu ve Ray Tracing "
            "kapalı tutmak FPS'i belirler. --launcher-skip ile doğrudan oyuna girin."
        ),
        tweak_ids=(
            "cpu_performance", "epp_performance", "scx_bpfland", "bbr", "zram", "swappiness",
            "max_map_count", "thp_madvise", "kwin_tearing", "gamemode", "mangohud",
            "game_performance", "shader_cache_size", "nvidia_max_perf", "amd_gpu_perf",
        ),
        launch=LaunchConfig(
            env=(("PROTON_ENABLE_WAYLAND", "1"),),
            wrappers=("gamemoderun", "mangohud"),
            game_args=("--launcher-skip",),
        ),
        launch_presets=(
            LaunchPreset(
                "FSR 4 yükseltmesi (RDNA4)",
                "RDNA4 ekran kartlarında FSR 3'ü FSR 4'e yükseltir (sürücü/Proton desteğiyle).",
                "FSR4_UPGRADE=1 PROTON_ENABLE_WAYLAND=1 gamemoderun %command% --launcher-skip",
            ),
            LaunchPreset(
                "NVIDIA RT düzeltmesi (RTX 30 serisi)",
                "Işın izleme açacaksanız VK_KHR_opacity_micromap uzantısını kapatın (sürücü hatası).",
                "VKD3D_DISABLE_EXTENSIONS=VK_KHR_opacity_micromap PROTON_ENABLE_WAYLAND=1 gamemoderun %command% --launcher-skip",
            ),
            LaunchPreset(
                "X11 güvenli mod",
                "NVIDIA + Wayland'de siyah ekran olursa Wayland bayrağını kaldırın.",
                "gamemoderun %command% --launcher-skip",
            ),
            LaunchPreset(
                "Overlay'siz (LD_PRELOAD temiz)",
                "Steam overlay'i kapatır; bazı sistemlerde stutter azalır.",
                "LD_PRELOAD=\"\" PROTON_ENABLE_WAYLAND=1 gamemoderun %command% --launcher-skip",
            ),
        ),
        graphics=(
            _gs("Yükseltme (DLSS / FSR / XeSS)", "Kalite",
                "En iyi görüntü/performans dengesi; Dengeli mod düşük GPU'larda."),
            _gs("Frame Generation", "Açık (taban 60+ FPS) / Kapalı (altında)",
                "Kare üretimi yalnızca taban FPS yeterliyken akıcılık sağlar, aksi halde gecikme ekler."),
            _gs("Ray Tracing", "Kapalı",
                "Proton'da RT FPS'i %40-50 düşürür; ilk kapatılacak ayar."),
            _gs("Ray Tracing — Yansımalar", "Orta (RT açılacaksa)",
                "Yalnızca yansımalar açıkken maliyet en düşüktür; diğer RT seçenekleri kapalı kalsın."),
            _gs("Kalabalık Yoğunluğu", "Orta",
                "Şehir merkezinde CPU darboğazını azaltır."),
            _gs("Gölgeler", "Orta", "Yüksek gölgeler GPU'yu yorar; Orta yeterli."),
            _gs("Yerel Gölge Ağı", "Orta", "Ekran alanı gölge maliyetini düşürür."),
            _gs("Doku Kalitesi", "Yüksek", "8 GB VRAM için.", "mid"),
            _gs("Doku Kalitesi", "Yüksek", "12 GB+ için; Ultra farkı küçük.", "high"),
            _gs("Doku Kalitesi", "Orta", "6 GB VRAM için.", "low"),
            _gs("Yansımalar (Screen Space)", "Orta", "Yüksek/Ultra ekran alanı maliyetini artırır."),
            _gs("Hareket Bulanıklığı / Kromatik Sapma / Film Greni", "Kapalı",
                "Netlik artar, hafif GPU kazancı sağlar."),
            _gs("Dikey Eşitleme (V-Sync)", "Kapalı", "VRR + KWin AllowTearing ile gecikme düşer."),
        ),
        tips=(
            "--launcher-skip başlatıcı ekranını atlar; doğrudan oyuna girersiniz.",
            "RDNA4'te FSR4_UPGRADE=1 FSR 4'ü etkinleştirir (sürücü ve Proton sürümü desteklemelidir).",
            "NVIDIA RTX 30/40'ta ışın izleme açacaksanız opacity micromap uzantısını devre dışı bırakan ortam değişkenini kullanın.",
            "Ayarlar → Grafik → Benchmark ile değişiklikleri ölçün; tek tek ayar denemek yerine ön ayarlarla karşılaştırın.",
        ),
        known_issues=(
            "Wayland'de bazı NVIDIA sürücülerinde PROTON_ENABLE_WAYLAND=1 siyah ekran yapabilir; env'i kaldırın.",
            "Ray Tracing + VKD3D büyük shader derleme takılmalarına yol açabilir; shader önbelleğini temizleyip yeniden ısıtın.",
        ),
        proton_notes=(
            "Proton-CachyOS / GE-Proton / Experimental. Ray Tracing VKD3D-Proton sürümüne bağlıdır; "
            "güncel Proton-CachyOS veya GE kullanın."
        ),
        sources=(
            ("ProtonDB — Cyberpunk 2077", "https://www.protondb.com/app/1091500"),
            ("PCGamingWiki — Cyberpunk 2077", "https://www.pcgamingwiki.com/wiki/Cyberpunk_2077"),
            ("Steam — Cyberpunk 2077", "https://store.steampowered.com/app/1091500/"),
            _CACHYOS_WIKI,
        ),
    ),
    # ------------------------------------------------------------ Elden Ring
    GameProfile(
        id="elden-ring",
        name="Elden Ring",
        steam_appid=1245620,
        mode="proton",
        accent="#c8a24a",
        tags=("action rpg", "açık dünya", "eac"),
        summary=(
            "60 FPS'e kilitli FromSoftware yapımı. EAC Proton'da çalışır; çevrimdışı oynamak "
            "isteyenler için EAC'siz başlatma reçetesi de vardır."
        ),
        tweak_ids=(
            "cpu_performance", "epp_performance", "scx_bpfland", "bbr", "zram", "swappiness",
            "thp_madvise", "kwin_tearing", "gamemode", "mangohud", "game_performance",
            "shader_cache_size", "nvidia_max_perf", "amd_gpu_perf",
        ),
        launch=LaunchConfig(
            env=(("PROTON_ENABLE_WAYLAND", "1"),),
            wrappers=("gamemoderun",),
        ),
        launch_presets=(
            LaunchPreset(
                "MangoHud ile",
                "FPS/frametime izleme; 60 FPS kilidinde düşüşleri yakalayın.",
                "PROTON_ENABLE_WAYLAND=1 gamemoderun mangohud %command%",
            ),
            LaunchPreset(
                "Çevrimdışı — EAC'siz (Çevrimiçi KAPALI)",
                "EAC'yi atlar, yalnızca tek oyunculu oynanır. Çevrimiçi özellikler devre dışı kalır.",
                "PROTON_ENABLE_WAYLAND=1 gamemoderun echo \"%command%\" | sed 's/start_protected_game.exe/eldenring.exe/' | sh",
            ),
            LaunchPreset(
                "X11 oturumu",
                "Wayland'de alt-tab/siyah ekran sorunlarında Wayland bayrağını kaldırın.",
                "gamemoderun %command%",
            ),
            LaunchPreset(
                "CachyOS game-performance",
                "PPD performance + governor otomatik; MangoHud ekli.",
                "PROTON_ENABLE_WAYLAND=1 game-performance mangohud %command%",
            ),
        ),
        graphics=(
            _gs("Çözünürlük", "1920x1080 (veya 2560x1440)",
                "Upscaler yok; 60 FPS için GPU gücüne göre seçin."),
            _gs("Kalite Ön Ayarı", "Yüksek",
                "Dengeli; 'En Yüksek' ile görsel fark küçük, maliyet yüksek."),
            _gs("Ray Tracing", "Kapalı",
                "Proton'da ağır; 60 FPS korunamaz ve çökme riski artar."),
            _gs("Gölge Kalitesi", "Orta", "En pahalı ayarlardan; Orta'da görsel fark az."),
            _gs("Çim Yoğunluğu", "Düşük (veya Orta)",
                "Açık alanlarda (Liurnia, Altus) CPU/GPU yükünü azaltır."),
            _gs("Efekt Kalitesi", "Orta", "Yağmur ve kızıl çürük efektleri pahalıdır."),
            _gs("Hareket Bulanıklığı (Motion Blur)", "Kapalı", "Görüntü netliği."),
            _gs("Dikey Eşitleme (V-Sync)", "Kapalı",
                "60 FPS kilidi zaten oyunda; yırtılma için VRR + KWin tearing kullanın."),
            _gs("Sistem Penceresi / Kenarlıksız", "Kenarlıksız Tam Ekran",
                "Wayland'de alt-tab ve ölçekleme daha sorunsuz."),
        ),
        tips=(
            "Oyun 60 FPS'e kilitli; daha yüksek kare hızı için resmi olmayan modlar gerekir (çevrimiçi oynamayın).",
            "Çevrimiçi oynamak için EAC'yi kapatmayın; 'Çevrimdışı' reçetesi yalnızca tek oyunculu içindir.",
            "Büyük açık alanlarda ilk girişte shader derlemesi nedeniyle kısa takılmalar normaldir; bölgeyi gezdikçe azalır.",
            "EAC çevrimiçi bağlantıyı reddederse Proton sürümünü güncelleyin (Proton-CachyOS / GE).",
        ),
        known_issues=(
            "EAC bazen Proton güncellemelerinden sonra çevrimiçi oturumu reddeder; Proton'u güncelleyin.",
            "Wayland'de alt-tab sonrası siyah ekran bazı sürücülerde görülür; PROTON_ENABLE_WAYLAND'ı kaldırın.",
        ),
        proton_notes=(
            "Proton-CachyOS / GE-Proton / Experimental. Easy Anti-Cheat, Steam Linux Runtime "
            "üzerinden çalışır. Çevrimiçi oynamak için varsayılan başlatıcıyı kullanın."
        ),
        sources=(
            ("ProtonDB — Elden Ring", "https://www.protondb.com/app/1245620"),
            ("PCGamingWiki — Elden Ring", "https://www.pcgamingwiki.com/wiki/Elden_Ring"),
            ("Steam — Elden Ring", "https://store.steampowered.com/app/1245620/"),
            _ARCH_GAMING,
        ),
    ),
    # -------------------------------------------------------- Baldur's Gate 3
    GameProfile(
        id="baldurs-gate-3",
        name="Baldur's Gate 3",
        steam_appid=1086940,
        mode="native",
        accent="#84cc16",
        tags=("rpg", "sıra tabanlı", "vulkan"),
        summary=(
            "Eylül 2025'ten beri yerel Linux (Vulkan) sürümü var. Act 3'te şehir kalabalığı "
            "CPU'yu zorlar; kalabalık yoğunluğu ve gölgeler en etkili ayarlardır."
        ),
        tweak_ids=(
            "max_map_count", "cpu_performance", "epp_performance", "scx_bpfland", "zram",
            "swappiness", "thp_madvise", "kwin_tearing", "gamemode", "mangohud",
            "game_performance", "shader_cache_size", "nvidia_max_perf", "amd_gpu_perf",
            "proton_cachyos",
        ),
        launch=LaunchConfig(
            env=(("SDL_VIDEODRIVER", "wayland"),),
            wrappers=("game-performance", "mangohud"),
        ),
        launch_presets=(
            LaunchPreset(
                "NVIDIA yerel düzeltmesi (__GL_13ebad)",
                "Yerel sürümde NVIDIA kartlarda takılmaları azalttığı bildirilen bayrak.",
                "SDL_VIDEODRIVER=wayland __GL_13ebad=0x1 game-performance mangohud %command%",
            ),
            LaunchPreset(
                "X11 (Wayland çökme/performans sorunları)",
                "NVIDIA + Wayland'de çökme olursa SDL'yi X11'e alın.",
                "SDL_VIDEODRIVER=x11 game-performance %command%",
            ),
            LaunchPreset(
                "Proton'a dön (uyumluluk)",
                "Yerel sürümde sorun yaşarsanız DX11/Proton ile çalıştırın.",
                "PROTON_ENABLE_WAYLAND=1 gamemoderun mangohud %command%",
            ),
            LaunchPreset(
                "GameMode + MangoHud (Wayland)",
                "GameMode ile sarmalanmış yerel sürüm; MangoHud frametime izleme.",
                "SDL_VIDEODRIVER=wayland gamemoderun mangohud %command%",
            ),
        ),
        graphics=(
            _gs("Render API", "Vulkan",
                "Yerel sürümde varsayılan ve en hızlı yol."),
            _gs("Yükseltme (FSR 2.2 / DLSS)", "Kalite",
                "Act 3'te FPS'i korur; Kalite modu net görüntü verir."),
            _gs("Model Kalitesi", "Orta", "6-8 GB VRAM için yeterli.", "low"),
            _gs("Model Kalitesi", "Yüksek", "12 GB+ VRAM için.", "high"),
            _gs("Gölgeler", "Orta",
                "CPU+GPU ortak yükü; Act 3'te en etkili tek ayar."),
            _gs("Kalabalık Yoğunluğu", "Orta",
                "Şehirdeki NPC sayısı Act 3'te CPU darboğazının ana nedeni."),
            _gs("Görüş Uzaklığı", "Orta", "Açık alanlarda GPU yükünü azaltır."),
            _gs("Doku Kalitesi", "Yüksek", "12 GB+ VRAM.", "high"),
            _gs("Doku Kalitesi", "Orta", "6-8 GB VRAM.", "mid"),
            _gs("Doku Kalitesi", "Düşük", "6 GB VRAM.", "low"),
            _gs("Hareket Bulanıklığı / Derinlik Alanı", "Kapalı", "Netlik ve küçük GPU kazancı."),
            _gs("Dikey Eşitleme (V-Sync)", "Kapalı", "VRR + KWin AllowTearing ile gecikme düşer."),
        ),
        tips=(
            "Steam → Özellikler → Uyumluluk'ta 'Steam Linux Runtime' seçin; Proton zorlamayın (yerel sürüm daha hızlı).",
            "NVIDIA'da yerel sürümde takılma olursa __GL_13ebad=0x1 ekleyin; sürücü 570+ önerilir.",
            "NVIDIA + Wayland'de çökme olursa SDL_VIDEODRIVER=x11 ile başlatın veya Proton'a dönün.",
            "Act 3'e gelmeden önce grafik ayarlarını gözden geçirin; kalabalık yoğunluğu en büyük etkiye sahiptir.",
        ),
        known_issues=(
            "Act 3 (Lower City) CPU darboğazı: kalabalık yoğunluğu ve gölgeleri düşürün.",
            "Yerel sürümde bazı sahnelerde Vulkan sürücü hatası (özellikle eski NVIDIA sürücüleri).",
            "Wayland'de alt-tab/çözünürlük değişimi sonrası siyah ekran bazı yapılandırmalarda görülebilir.",
        ),
        proton_notes=(
            "Yerel Linux sürümü önerilir (Vulkan). Sorun olursa Proton-CachyOS / GE-Proton "
            "ile DX11 modu da çalışır."
        ),
        sources=(
            ("ProtonDB — Baldur's Gate 3", "https://www.protondb.com/app/1086940"),
            ("PCGamingWiki — Baldur's Gate 3", "https://www.pcgamingwiki.com/wiki/Baldur%27s_Gate_3"),
            ("Steam — Baldur's Gate 3", "https://store.steampowered.com/app/1086940/"),
            _CACHYOS_WIKI,
        ),
    ),
    # ------------------------------------------------ Red Dead Redemption 2
    GameProfile(
        id="rdr2",
        name="Red Dead Redemption 2",
        steam_appid=1174180,
        mode="proton",
        accent="#dc2626",
        tags=("açık dünya", "western", "vulkan"),
        summary=(
            "Proton'da Vulkan (veya DX12/VKD3D). Su fiziği, aynalar ve çim gölgeleri en pahalı "
            "ayarlardır. Red Dead Online Linux'ta oynanamaz; hikâye modu sorunsuzdur."
        ),
        tweak_ids=(
            "max_map_count", "cpu_performance", "epp_performance", "zram", "swappiness",
            "thp_madvise", "kwin_tearing", "gamemode", "mangohud", "game_performance",
            "shader_cache_size", "nvidia_max_perf", "amd_gpu_perf",
        ),
        launch=LaunchConfig(
            env=(("PROTON_ENABLE_WAYLAND", "1"),),
            wrappers=("gamemoderun", "mangohud"),
        ),
        launch_presets=(
            LaunchPreset(
                "Vulkan + CPU yük dengeleme",
                "Vulkan'ı açıkça zorlar ve CPU yükünü çekirdeklere dengeler.",
                "PROTON_ENABLE_WAYLAND=1 gamemoderun %command% -vulkan -cpuLoadRebalancing",
            ),
            LaunchPreset(
                "DX12 (Vulkan sorunları için)",
                "Vulkan'da doku bozulması/çökme olursa DX12 + VKD3D deneyin.",
                "PROTON_ENABLE_WAYLAND=1 gamemoderun %command% -dx12",
            ),
            LaunchPreset(
                "Pipeline cache'siz başlat",
                "Bozuk pipeline önbelleği stutter yapıyorsa atlayarak başlatın.",
                "PROTON_ENABLE_WAYLAND=1 gamemoderun %command% -ignorepipelinecache",
            ),
            LaunchPreset(
                "X11 + GameMode",
                "Wayland sorunlarında sade X11.",
                "gamemoderun %command%",
            ),
        ),
        graphics=(
            _gs("Vulkan", "Açık",
                "Proton'da DX12'ye (VKD3D) göre genelde daha kararlı ve hızlı."),
            _gs("Kalite Ön Ayarı", "Dengeli (Dengeli/Dengeli)",
                "Özel ayarlar için başlangıç noktası."),
            _gs("Doku Kalitesi", "Orta", "6 GB VRAM.", "low"),
            _gs("Doku Kalitesi", "Yüksek", "8 GB VRAM.", "mid"),
            _gs("Doku Kalitesi", "Yüksek", "12 GB+ VRAM; Ultra farkı küçük.", "high"),
            _gs("Su Fiziği Kalitesi", "Orta (Düşük)", "En pahalı ayarlardan; Orta'da görsel fark az."),
            _gs("Ayna Kalitesi", "Orta", "Yansımalar GPU'yu ciddi yorar."),
            _gs("MSAA", "Kapalı", "Vulkan'da MSAA çok ağır; TAA kullanın."),
            _gs("TAA", "Orta", "Kenar yumuşatma için en verimli seçenek."),
            _gs("Çim Gölgeleri", "Düşük", "GPU'yu en çok yoran ayarlardan."),
            _gs("Gölge Kalitesi", "Orta", "Dengeli."),
            _gs("Uzaktan Gölge Kalitesi", "Orta", "Dengeli."),
            _gs("Dikey Eşitleme (V-Sync)", "Kapalı", "VRR + KWin tearing ile gecikme düşer."),
        ),
        tips=(
            "Vulkan'da stutter için shader önbelleğini temizleyip oyunu yeniden açın; ilk bölgede derleme tamamlansın.",
            "6 GB VRAM'de doku kalitesini Orta yapın; aşım takılma yapar.",
            "Red Dead Online'da anti-cheat Linux'u desteklemiyor; hikâye modu oynanır.",
            "--useEpicGamesOverlay gerekmez; Steam dışı sürümlerde Rockstar Launcher'ı ayrıca açmayın.",
        ),
        known_issues=(
            "Vulkan'da bazı AMD sürücülerinde doku bozulması; -dx12 veya sürücü güncellemesi.",
            "Red Dead Online: anti-cheat Linux'u desteklemiyor.",
        ),
        proton_notes=(
            "Proton-CachyOS / GE-Proton / Experimental. Vulkan ve DX12 (VKD3D) arasında "
            "-dx12 / -vulkan ile geçiş yapılabilir."
        ),
        sources=(
            ("ProtonDB — RDR2", "https://www.protondb.com/app/1174180"),
            ("PCGamingWiki — Red Dead Redemption 2", "https://www.pcgamingwiki.com/wiki/Red_Dead_Redemption_2"),
            ("Steam — RDR2", "https://store.steampowered.com/app/1174180/"),
            _ARCH_GAMING,
        ),
    ),
    # -------------------------------------------------------- The Witcher 3
    GameProfile(
        id="witcher-3",
        name="The Witcher 3: Wild Hunt",
        steam_appid=292030,
        mode="proton",
        accent="#c08457",
        tags=("rpg", "açık dünya", "dx12"),
        summary=(
            "Next-gen 4.0 güncellemesiyle DX12'ye geçti; Proton'da VKD3D kullanır. Ray Tracing ve "
            "HairWorks kapatıldığında yüksek kare hızlarına ulaşır."
        ),
        tweak_ids=(
            "max_map_count", "cpu_performance", "epp_performance", "zram", "swappiness",
            "thp_madvise", "kwin_tearing", "gamemode", "mangohud", "game_performance",
            "shader_cache_size", "nvidia_max_perf", "amd_gpu_perf",
        ),
        launch=LaunchConfig(
            wrappers=("gamemoderun", "mangohud"),
        ),
        launch_presets=(
            LaunchPreset(
                "Wayland Proton + GameMode",
                "Proton'un Wayland sürücüsünü dener; sorun olursa kaldırın.",
                "PROTON_ENABLE_WAYLAND=1 gamemoderun %command%",
            ),
            LaunchPreset(
                "CachyOS game-performance + MangoHud",
                "PPD performance otomatik; MangoHud izleme.",
                "PROTON_ENABLE_WAYLAND=1 game-performance mangohud %command%",
            ),
            LaunchPreset(
                "gamescope tam ekran",
                "gamescope ile tam ekran ve düşük gecikmeli sunum.",
                "gamemoderun gamescope -f -- %command%",
            ),
            LaunchPreset(
                "X11 güvenli mod",
                "Wayland'de sorun yaşarsanız.",
                "gamemoderun %command%",
            ),
        ),
        graphics=(
            _gs("Ray Tracing", "Kapalı", "Proton/VKD3D'de RT çok ağır; FPS'i yarıya indirebilir."),
            _gs("Kalite Ön Ayarı", "Yüksek",
                "Dengeli; 'Ultra' ile görsel fark küçük."),
            _gs("Doku Kalitesi", "Yüksek",
                "VRAM'e göre; 6 GB'da Orta."),
            _gs("Gölge Kalitesi", "Orta", "6-8 GB VRAM.", "low"),
            _gs("Gölge Kalitesi", "Yüksek", "12 GB+ VRAM.", "high"),
            _gs("Çim Yoğunluğu", "Orta", "Açık alanlarda GPU/CPU yükünü azaltır."),
            _gs("HairWorks", "Kapalı", "GameWorks saç tekniği Proton'da ek yük getirir."),
            _gs("Hareket Bulanıklığı (Motion Blur)", "Kapalı", "Netlik."),
            _gs("Dikey Eşitleme (V-Sync)", "Kapalı", "VRR + KWin AllowTearing."),
            _gs("Kare Hızı Limiti", "Sınırsız (VRR) veya Hz-3", "VRR açıkken kare hızını sınırlamayın."),
        ),
        tips=(
            "Next-gen 4.0 sonrası DX12 + VKD3D kullanılır; ilk açılışta shader derlemesi uzun sürebilir.",
            "Ray Tracing ve HairWorks'ü kapatmak en büyük FPS kazancını verir.",
            "DX12'de stutter devam ederse Proton sürümünü değiştirin (Proton-CachyOS / GE).",
        ),
        known_issues=(
            "4.0 güncellemesi sonrası DX12'de shader derleme stutter'ı; önbellek ısındıkça azalır.",
            "HairWorks açıkken bazı sahnelerde belirgin FPS düşüşü.",
        ),
        proton_notes=(
            "Proton-CachyOS / GE-Proton / Experimental. Next-gen sürüm VKD3D-Proton (DX12) kullanır."
        ),
        sources=(
            ("ProtonDB — The Witcher 3", "https://www.protondb.com/app/292030"),
            ("PCGamingWiki — The Witcher 3", "https://www.pcgamingwiki.com/wiki/The_Witcher_3:_Wild_Hunt"),
            ("Steam — The Witcher 3", "https://store.steampowered.com/app/292030/"),
            _CACHYOS_WIKI,
        ),
    ),
    # ---------------------------------------------------------------- Dota 2
    GameProfile(
        id="dota-2",
        name="Dota 2",
        steam_appid=570,
        mode="native",
        accent="#ef4444",
        tags=("moba", "rekabetçi", "multiplayer", "vulkan"),
        summary=(
            "Linux'ta yerel sürüm. Vulkan renderer'ı OpenGL'den belirgin şekilde daha hızlıdır; "
            "düşük gecikme ve kararlı frametime için GameMode + MangoHud idealdir."
        ),
        tweak_ids=(
            "cpu_performance", "epp_performance", "scx_bpfland", "bbr", "zram", "swappiness",
            "kwin_tearing", "gamemode", "mangohud", "game_performance",
            "nvidia_max_perf", "amd_gpu_perf",
        ),
        launch=LaunchConfig(
            wrappers=("gamemoderun", "mangohud"),
            game_args=("-novid", "-console", "-vulkan"),
        ),
        launch_presets=(
            LaunchPreset(
                "CachyOS game-performance + MangoHud",
                "PPD performance otomatik; MangoHud izleme.",
                "game-performance mangohud %command% -novid -console -vulkan",
            ),
            LaunchPreset(
                "Wayland + GameMode",
                "Wayland oturumunda yerel Vulkan ile deneysel olarak daha düşük gecikme.",
                "SDL_VIDEODRIVER=wayland gamemoderun mangohud %command% -novid -console -vulkan",
            ),
            LaunchPreset(
                "MangoHud'suz sade",
                "Overlay istemeyenler için.",
                "gamemoderun %command% -novid -console -vulkan",
            ),
            LaunchPreset(
                "Overlay'siz (LD_PRELOAD temiz)",
                "Steam overlay'i kapatır; fare/performans sorunlarında deneyin.",
                "LD_PRELOAD=\"\" gamemoderun %command% -novid -console -vulkan",
            ),
        ),
        graphics=(
            _gs("Render API", "Vulkan", "OpenGL'e göre belirgin daha yüksek FPS ve daha düşük CPU yükü."),
            _gs("Doku Kalitesi", "Yüksek", "Modern GPU'larda FPS maliyeti düşük."),
            _gs("Gölgeler", "Yüksek", "Rekabette görüş için yüksek tutun.", ),
            _gs("Gölgeler", "Orta", "6 GB VRAM / düşük GPU.", "low"),
            _gs("Su Kalitesi", "Yüksek", "Görsel etki yüksek, maliyet orta."),
            _gs("Ortam Efektleri", "Yüksek", "Dengeli."),
            _gs("Yansımalar", "Yüksek", "Dengeli."),
            _gs("Dikey Eşitleme (V-Sync)", "Kapalı", "Gecikmeyi düşürür."),
            _gs("Maksimum FPS", "Monitör Hz (ör. 144/240)", "Sabit yüksek kare hızı ve düşük gecikme."),
            _gs("Kenar Yumuşatma", "FXAA / Kapalı", "Rekabette netlik; MSAA pahalı."),
        ),
        tips=(
            "Yerel sürümü kullanın (-vulkan ile); Proton'a gerek yoktur.",
            "-novid açılış videosunu atlar, -console hata ayıklama konsolunu açar.",
            "İlk maçtan önce bot maçı veya demo ile shader önbelleğini ısıtın.",
            "NVIDIA + Wayland'de fare yakalama sorunlarında oyun içi görüntü modunu 'Tam Ekran Pencere' yapın.",
        ),
        known_issues=(
            "OpenGL'de düşük FPS ve yüksek CPU kullanımı; -vulkan kullanın.",
            "Wayland + NVIDIA'da fare yakalama sorunları; X11 veya tam ekran pencere modu.",
        ),
        proton_notes="Proton gerekmez; yerel Vulkan sürümü kullanılmalıdır.",
        sources=(
            ("Steam — Dota 2", "https://store.steampowered.com/app/570/"),
            ("ProtonDB — Dota 2", "https://www.protondb.com/app/570"),
            ("PCGamingWiki — Dota 2", "https://www.pcgamingwiki.com/wiki/Dota_2"),
            _ARCH_GAMING,
        ),
    ),
    # --------------------------------------------------------- Helldivers 2
    GameProfile(
        id="helldivers-2",
        name="Helldivers 2",
        steam_appid=553850,
        mode="proton",
        accent="#38bdf8",
        tags=("co-op", "shooter", "dx12", "anti-cheat"),
        summary=(
            "DX12 + nProtect GameGuard; Proton'da çalışır. İlk maçlarda shader derleme stutter'ı, "
            "ses çıtırtısı ve NVIDIA Wayland performansı bilinen konulardır."
        ),
        tweak_ids=(
            "max_map_count", "cpu_performance", "epp_performance", "scx_bpfland", "bbr", "zram",
            "swappiness", "thp_madvise", "kwin_tearing", "gamemode", "mangohud",
            "game_performance", "shader_cache_size", "nvidia_max_perf", "amd_gpu_perf",
            "pipewire_rt",
        ),
        launch=LaunchConfig(
            env=(("PROTON_ENABLE_WAYLAND", "1"),),
            wrappers=("gamemoderun",),
        ),
        launch_presets=(
            LaunchPreset(
                "MangoHud ile",
                "Frametime ve FPS izleme.",
                "PROTON_ENABLE_WAYLAND=1 gamemoderun mangohud %command%",
            ),
            LaunchPreset(
                "Ses çıtırtısı düzeltmesi",
                "PulseAudio/PipeWire tampon gecikmesini artırarak çıtırtıyı azaltır.",
                "PULSE_LATENCY_MSEC=84 PROTON_ENABLE_WAYLAND=1 gamemoderun %command%",
            ),
            LaunchPreset(
                "DX11 modu (HDR/upscaling yok)",
                "DX12 sorunlarında (çökme/bozuk görüntü) D3D11'e düşer.",
                "PROTON_ENABLE_WAYLAND=1 gamemoderun %command% --use-d3d11",
            ),
            LaunchPreset(
                "X11 (NVIDIA Wayland performansı düşükse)",
                "NVIDIA'da Wayland performansı düşükse Wayland bayrağını kaldırın.",
                "gamemoderun %command%",
            ),
        ),
        graphics=(
            _gs("Render API", "DX12 (varsayılan)",
                "DX11'e göre daha iyi performans; sorun olursa --use-d3d11."),
            _gs("Kalite Ön Ayarı", "Düşük", "6 GB VRAM.", "low"),
            _gs("Kalite Ön Ayarı", "Orta", "8 GB VRAM.", "mid"),
            _gs("Kalite Ön Ayarı", "Yüksek", "12 GB+ VRAM.", "high"),
            _gs("Doku Kalitesi", "Orta", "6-8 GB VRAM.", "low"),
            _gs("Doku Kalitesi", "Yüksek", "12 GB+ VRAM.", "mid"),
            _gs("Doku Kalitesi", "Yüksek", "12 GB+ VRAM.", "high"),
            _gs("Screen-Space GI (Küresel Aydınlatma)", "Kapalı (veya Orta)",
                "Pahalı ekran alanı tekniği; kapatmak FPS'i belirgin artırır."),
            _gs("Gölge Kalitesi", "Orta", "Dengeli; Düşük'te görsel kayıp belirgin."),
            _gs("Partikül Kalitesi", "Orta", "Böcek patlamalarında FPS'i korur."),
            _gs("Hareket Bulanıklığı (Motion Blur)", "Kapalı", "Netlik."),
            _gs("Dikey Eşitleme (V-Sync)", "Kapalı", "VRR + KWin AllowTearing."),
            _gs("Maksimum FPS", "Monitör Hz (ör. 120)", "Sabit kare hızı, düşük gecikme."),
        ),
        tips=(
            "DX12 shader derlemesi ilk maçlarda takılabilir; birkaç görevden sonra belirgin azalır.",
            "NVIDIA'da Wayland performansı düşükse PROTON_ENABLE_WAYLAND=1 kaldırın veya X11 + gamescope kullanın.",
            "Ses çıtırtısı için PULSE_LATENCY_MSEC=84 ekleyin; PipeWire RT önceliği de yardımcı olur.",
            "Steam shader pre-caching büyük önbellek üretir; 'Shader önbelleğini temizle' güvenle kullanılabilir.",
        ),
        known_issues=(
            "nProtect GameGuard Proton'da çalışır; bazı Proton sürümlerinde başlatma hatası verir — Proton-CachyOS/GE güncelleyin.",
            "DX12'de bazı AMD sürücülerinde çökme; --use-d3d11 (HDR yok) alternatif.",
        ),
        proton_notes=(
            "Proton-CachyOS / GE-Proton / Experimental. GameGuard kullanıcı alanında çalışır, "
            "çekirdek modülü gerektirmez."
        ),
        sources=(
            ("ProtonDB — Helldivers 2", "https://www.protondb.com/app/553850"),
            ("PCGamingWiki — Helldivers 2", "https://www.pcgamingwiki.com/wiki/Helldivers_2"),
            ("Steam — Helldivers 2", "https://store.steampowered.com/app/553850/"),
            _CACHYOS_WIKI,
        ),
    ),
    # ------------------------------------------------- Black Myth: Wukong
    GameProfile(
        id="black-myth-wukong",
        name="Black Myth: Wukong",
        steam_appid=2358720,
        mode="proton",
        accent="#e879f9",
        tags=("action rpg", "unreal engine 5", "dx12"),
        summary=(
            "Unreal Engine 5 + DX12. Lumen ve yüksek doku ayarları ağırdır; upscaler (DLSS/FSR/XeSS) "
            "ve Ray Tracing kapalı olmadan 60 FPS zordur."
        ),
        tweak_ids=(
            "max_map_count", "cpu_performance", "epp_performance", "scx_bpfland", "zram",
            "swappiness", "thp_madvise", "kwin_tearing", "gamemode", "mangohud",
            "game_performance", "shader_cache_size", "nvidia_max_perf", "amd_gpu_perf",
        ),
        launch=LaunchConfig(
            wrappers=("gamemoderun", "mangohud"),
        ),
        launch_presets=(
            LaunchPreset(
                "Wayland Proton + GameMode",
                "Proton'un Wayland yolunu dener; sorun olursa kaldırın.",
                "PROTON_ENABLE_WAYLAND=1 gamemoderun mangohud %command%",
            ),
            LaunchPreset(
                "X11 güvenli mod (PROTON_ENABLE_WAYLAND=0)",
                "NVIDIA + Wayland'de siyah ekran/FPS düşüşü olursa.",
                "PROTON_ENABLE_WAYLAND=0 gamemoderun %command%",
            ),
            LaunchPreset(
                "CachyOS game-performance",
                "PPD performance otomatik.",
                "PROTON_ENABLE_WAYLAND=1 game-performance mangohud %command%",
            ),
            LaunchPreset(
                "Overlay'siz (LD_PRELOAD temiz)",
                "Steam overlay'i kapatır; UE5 oyunlarında stutter'ı azaltabilir.",
                "LD_PRELOAD=\"\" PROTON_ENABLE_WAYLAND=1 gamemoderun %command%",
            ),
        ),
        graphics=(
            _gs("Yükseltme (DLSS / FSR / XeSS)", "Kalite",
                "UE5 ağır; upscaler 60 FPS için neredeyse zorunlu."),
            _gs("Frame Generation", "Kapalı (60 altı) / Açık (60+ Hz)",
                "Taban FPS yeterliyken akıcılık sağlar; aksi halde gecikme ekler."),
            _gs("Ray Tracing", "Kapalı", "Proton'da RT çok ağır; FPS'i yarıdan fazla düşürür."),
            _gs("Görsel Kalite", "Orta", "Dengeli; Yüksek'te maliyet hızla artar."),
            _gs("Gölge Kalitesi", "Orta", "Dengeli."),
            _gs("Doku Kalitesi", "Yüksek", "12 GB+ VRAM.", "high"),
            _gs("Doku Kalitesi", "Orta", "6-8 GB VRAM.", "low"),
            _gs("Doku Kalitesi", "Orta", "8 GB VRAM.", "mid"),
            _gs("Saç (Hair Strand)", "Orta (veya Kapalı)",
                "UE5 saç/sakal strand sistemi pahalıdır; kapatmak gözle görülür FPS kazandırır."),
            _gs("Bitki Örtüsü Yoğunluğu", "Orta", "Orman sahnelerinde GPU yükünü azaltır."),
            _gs("Küresel Aydınlatma (Lumen)", "Orta (veya Kapalı)", "UE5 Lumen sahne başına çok pahalıdır."),
            _gs("Hareket Bulanıklığı (Motion Blur)", "Kapalı", "Netlik."),
            _gs("Dikey Eşitleme (V-Sync)", "Kapalı", "VRR + KWin AllowTearing."),
        ),
        tips=(
            "UE5 oyunu; ilk açılışta shader derlemesi uzun sürebilir, sabırla bekleyin.",
            "Upscaler olmadan 1080p'de bile ağırdır; DLSS/FSR/XeSS Kalite kullanın.",
            "Ray Tracing kapalıyken VKD3D yükü azalır; 60 FPS hedefi için RT'yi açmayın.",
            "8 GB VRAM'de doku ayarlarını Orta'da tutun; VRAM aşımı belirgin stutter yapar.",
        ),
        known_issues=(
            "Benchmark aracı Proton'da bazen çökebilir; oyunu doğrudan başlatın.",
            "10 GB altı VRAM'de yüksek doku ayarlarında takılma.",
            "Wayland'de bazı sürücülerde siyah ekran; PROTON_ENABLE_WAYLAND'ı kaldırın.",
        ),
        proton_notes=(
            "Proton-CachyOS / GE-Proton / Experimental. VKD3D-Proton (DX12) kullanır; "
            "UE5 shader derlemesi için geniş shader önbelleği (12 GB) faydalıdır."
        ),
        sources=(
            ("ProtonDB — Black Myth: Wukong", "https://www.protondb.com/app/2358720"),
            ("PCGamingWiki — Black Myth: Wukong", "https://www.pcgamingwiki.com/wiki/Black_Myth:_Wukong"),
            ("Steam — Black Myth: Wukong", "https://store.steampowered.com/app/2358720/"),
            _CACHYOS_WIKI,
        ),
    ),
)

_BY_ID: dict[str, GameProfile] = {g.id: g for g in GAMES}
_BY_APPID: dict[int, GameProfile] = {g.steam_appid: g for g in GAMES}


def all_games() -> tuple[GameProfile, ...]:
    return GAMES


def by_id(game_id: str) -> GameProfile | None:
    return _BY_ID.get(game_id)


def by_appid(appid: int) -> GameProfile | None:
    return _BY_APPID.get(int(appid))


def _fold(text: str) -> str:
    """Türkçe İ/I dahil büyük/küçük harf duyarsız arama için sadeleştirir."""
    return text.replace("İ", "i").replace("I", "i").casefold()


def search(query: str) -> list[GameProfile]:
    """Ad, etiket ve özette arama (Türkçe büyük/küçük harf duyarsız)."""
    q = _fold((query or "").strip())
    if not q:
        return list(GAMES)
    out: list[GameProfile] = []
    for g in GAMES:
        hay = _fold(" ".join((g.name, g.summary, " ".join(g.tags), str(g.steam_appid), g.mode_label)))
        if q in hay:
            out.append(g)
    return out
