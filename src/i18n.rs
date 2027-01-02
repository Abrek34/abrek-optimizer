use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

static CURRENT: OnceLock<Mutex<String>> = OnceLock::new();
static EN_MAP: OnceLock<HashMap<String, String>> = OnceLock::new();

fn current_lock() -> &'static Mutex<String> {
    CURRENT.get_or_init(|| Mutex::new("tr".to_string()))
}

pub fn config_dir() -> PathBuf {
    crate::core::paths::config_dir()
}

pub fn config_file() -> PathBuf {
    config_dir().join("config.json")
}

pub fn languages() -> Vec<(&'static str, &'static str)> {
    vec![("tr", "Türkçe"), ("en", "English")]
}

pub fn load() {
    let mut lang = "tr".to_string();
    if let Ok(text) = fs::read_to_string(config_file()) {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) {
            if let Some(l) = v.get("language").and_then(|x| x.as_str()) {
                if l == "tr" || l == "en" {
                    lang = l.to_string();
                }
            }
        }
    }
    if let Ok(mut cur) = current_lock().lock() {
        *cur = lang;
    }
}

pub fn save(lang: &str) {
    if lang != "tr" && lang != "en" {
        return;
    }
    if let Ok(mut cur) = current_lock().lock() {
        *cur = lang.to_string();
    }
    let _ = fs::create_dir_all(config_dir());
    let mut data: serde_json::Value = fs::read_to_string(config_file())
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_else(|| serde_json::json!({}));
    if let Some(obj) = data.as_object_mut() {
        obj.insert("language".to_string(), serde_json::json!(lang));
    } else {
        data = serde_json::json!({"language": lang});
    }
    let _ = fs::write(
        config_file(),
        serde_json::to_string_pretty(&data).unwrap_or_default(),
    );
}

pub fn current() -> String {
    current_lock()
        .lock()
        .map(|s| s.clone())
        .unwrap_or_else(|_| "tr".to_string())
}

fn en_map() -> &'static HashMap<String, String> {
    EN_MAP.get_or_init(|| {
        let mut m: HashMap<String, String> = HashMap::with_capacity(600);
        m.insert("Abrek Program Silme Aracı".to_string(), "Abrek Program Removal Tool".to_string());
        m.insert("Paket yöneticisi".to_string(), "Package manager".to_string());
        m.insert("Bilgi".to_string(), "Info".to_string());
        m.insert("Onayla".to_string(), "Confirm".to_string());
        m.insert("Hata".to_string(), "Error".to_string());
        m.insert("Uyarı".to_string(), "Warning".to_string());
        m.insert("İptal".to_string(), "Cancel".to_string());
        m.insert("Yenile".to_string(), "Refresh".to_string());
        m.insert("Yükleniyor...".to_string(), "Loading...".to_string());
        m.insert("Tümünü seç".to_string(), "Select all".to_string());
        m.insert("Yardım".to_string(), "Help".to_string());
        m.insert("Oyun Modu".to_string(), "Game Mode".to_string());
        m.insert("Sistem Durumu".to_string(), "System Status".to_string());
        m.insert("CS2 / Rekabetçi FPS için Önerilenler".to_string(), "Recommended for CS2 / Competitive FPS".to_string());
        m.insert("Önerilenleri sırayla uygula".to_string(), "Apply recommendations in order".to_string());
        m.insert("Durumu yenile".to_string(), "Refresh status".to_string());
        m.insert("Uygulanacak öneri yok.".to_string(), "No recommendations to apply.".to_string());
        m.insert("Toplam".to_string(), "Total".to_string());
        m.insert("Devam edilsin mi?".to_string(), "Continue?".to_string());
        m.insert("Hayır".to_string(), "No".to_string());
        m.insert("Evet".to_string(), "Yes".to_string());
        m.insert("Paketler / Kaldırma".to_string(), "Packages / Removal".to_string());
        m.insert("Temizleme".to_string(), "Cleanup".to_string());
        m.insert("Başlangıç".to_string(), "Startup".to_string());
        m.insert("Performans".to_string(), "Performance".to_string());
        m.insert("Paket ara...".to_string(), "Search packages...".to_string());
        m.insert("Ad".to_string(), "Name".to_string());
        m.insert("Sürüm".to_string(), "Version".to_string());
        m.insert("Boyut".to_string(), "Size".to_string());
        m.insert("Açıklama".to_string(), "Description".to_string());
        m.insert("Yapılandırma + bağımlılıkları sil (-Rns / purge)".to_string(), "Remove configs + dependencies (-Rns / purge)".to_string());
        m.insert("Pacman'da -Rns: konfig dosyalarını ve kullanılmayan bağımlılıkları siler.".to_string(), "Pacman -Rns: removes config files and unused dependencies.".to_string());
        m.insert("Bağımlı paketleri de kaldır (cascade)".to_string(), "Also remove dependent packages (cascade)".to_string());
        m.insert("Bu paketi gerektiren DİĞER paketleri de kaldırır.\nÖrn: 'gamescope' kaldırılırken 'cachyos-gaming-applications' meta-paketi de gider.\nDİKKAT: Beklenmedik kadar çok paket kaldırılabilir.".to_string(), "Also removes OTHER packages that require this one.\nE.g.: removing 'gamescope' will also remove the 'cachyos-gaming-applications' meta-package.\nWARNING: Unexpectedly many packages may be removed.".to_string());
        m.insert("Neye bağımlı?".to_string(), "What depends on this?".to_string());
        m.insert("Seçili paketin hangi başka paketler tarafından gerektirildiğini gösterir.".to_string(), "Shows which other packages require the selected one.".to_string());
        m.insert("Yetim paketleri kaldır".to_string(), "Remove orphan packages".to_string());
        m.insert("Paket önbelleğini temizle".to_string(), "Clean package cache".to_string());
        m.insert("Seçilenleri kaldır".to_string(), "Remove selected".to_string());
        m.insert("Lütfen kaldırılacak paket(ler)i seçin.".to_string(), "Please select package(s) to remove.".to_string());
        m.insert("Lütfen bir paket seçin.".to_string(), "Please select a package.".to_string());
        m.insert("Yetim paketler kaldırılsın mı?".to_string(), "Remove orphan packages?".to_string());
        m.insert("Paket önbelleği temizlensin mi?".to_string(), "Clean package cache?".to_string());
        m.insert("Pacman bu işlemi reddediyor:".to_string(), "Pacman rejected this operation:".to_string());
        m.insert("Çünkü seçtiğiniz paketlere başka paketler bağımlı. Cascade modunu açıp tekrar deneyin (alttaki kutu).".to_string(), "Because other packages depend on what you selected. Enable cascade mode and try again (checkbox below).".to_string());
        m.insert("Bağımlılık çatışması".to_string(), "Dependency conflict".to_string());
        m.insert("İşlem başlatılamadı.".to_string(), "Operation could not be started.".to_string());
        m.insert("Cascade'i aç ve tekrar dene".to_string(), "Enable cascade and retry".to_string());
        m.insert("Toplam <b>{n}</b> paket kaldırılacak.".to_string(), "<b>{n}</b> packages will be removed in total.".to_string());
        m.insert("Seçtiğiniz: {n}".to_string(), "Your selection: {n}".to_string());
        m.insert("Ek (bağımlılar/cascade): {n}".to_string(), "Additional (dependents/cascade): {n}".to_string());
        m.insert("Seçilen ({n}):".to_string(), "Selected ({n}):".to_string());
        m.insert("— Ek olarak kaldırılacak —".to_string(), "— Additionally removed —".to_string());
        m.insert("… ve {n} tane daha".to_string(), "… and {n} more".to_string());
        m.insert("⚠ CASCADE: meta paketler ve bağımlılar da kaldırılacak.".to_string(), "⚠ CASCADE: meta packages and dependents will also be removed.".to_string());
        m.insert("Desteklenmiyor".to_string(), "Not supported".to_string());
        m.insert("Bu paket yöneticisi için desteklenmiyor.".to_string(), "Not supported for this package manager.".to_string());
        m.insert("Komut çalıştırılamadı: {e}\n\nKomut: {cmd}".to_string(), "Could not run command: {e}\n\nCommand: {cmd}".to_string());
        m.insert("'{name}' neye bağımlı?".to_string(), "What depends on '{name}'?".to_string());
        m.insert("<b>{name}</b> paketini gerektirenler:".to_string(), "Packages requiring <b>{name}</b>:".to_string());
        m.insert("(çıktı yok)".to_string(), "(no output)".to_string());
        m.insert("Temizlenecek hedefleri seçin. <b>Root</b> gerektiren öğeler pkexec yardımcısıyla (yardımcı yoksa terminalde sudo ile) çalıştırılır.".to_string(), "Select cleanup targets. Items requiring <b>root</b> are run via the pkexec helper (or with sudo in a terminal if the helper is missing).".to_string());
        m.insert("Hedef".to_string(), "Target".to_string());
        m.insert("Tara (boyutları hesapla)".to_string(), "Scan (calculate sizes)".to_string());
        m.insert("Seçilenleri Temizle".to_string(), "Clean selected".to_string());
        m.insert("Journal log'larını 7 günde tut".to_string(), "Keep journal logs for 7 days".to_string());
        m.insert("Toplam: —".to_string(), "Total: —".to_string());
        m.insert("Toplam: <b>{size}</b>".to_string(), "Total: <b>{size}</b>".to_string());
        m.insert("Tarama başladı...".to_string(), "Scanning...".to_string());
        m.insert("Tarama tamam. Toplam: {size}".to_string(), "Scan done. Total: {size}".to_string());
        m.insert("Lütfen temizlenecek hedef seçin.".to_string(), "Please select cleanup targets.".to_string());
        m.insert("{n} hedef temizlenecek. Bu işlem geri alınamaz. Devam?".to_string(), "{n} targets will be cleaned. This cannot be undone. Continue?".to_string());
        m.insert("✓ {label}: {size} boşaltıldı".to_string(), "✓ {label}: {size} freed".to_string());
        m.insert(" ({n} hata)".to_string(), " ({n} errors)".to_string());
        m.insert("<b>Toplam boşaltılan (kullanıcı): {size}</b>".to_string(), "<b>Total freed (user): {size}</b>".to_string());
        m.insert("↗ {label}: terminalde çalıştırılıyor (root)".to_string(), "↗ {label}: running in terminal (root)".to_string());
        m.insert("Kullanıcı önbelleği (~/.cache)".to_string(), "User cache (~/.cache)".to_string());
        m.insert("Uygulama önbellek dosyaları. Güvenle silinebilir.".to_string(), "Application cache files. Safe to delete.".to_string());
        m.insert("Çöp kutusu".to_string(), "Trash".to_string());
        m.insert("Çöp kutusundaki dosyalar.".to_string(), "Files in the trash.".to_string());
        m.insert("Thumbnail önbelleği".to_string(), "Thumbnail cache".to_string());
        m.insert("Resim küçük görsel önbellekleri.".to_string(), "Image thumbnail cache.".to_string());
        m.insert("Tarayıcı önbelleği (Firefox/Chromium)".to_string(), "Browser cache (Firefox/Chromium)".to_string());
        m.insert("Tarayıcılara ait disk önbellekleri.".to_string(), "Browser disk caches.".to_string());
        m.insert("Geçici dosyalar (/tmp)".to_string(), "Temporary files (/tmp)".to_string());
        m.insert("Sistem geçici klasörü. Açık uygulamalar etkilenebilir.".to_string(), "System temp folder. Open apps may be affected.".to_string());
        m.insert("Sistem logları (journalctl)".to_string(), "System logs (journalctl)".to_string());
        m.insert("Sistem günlükleri. journalctl --vacuum kullanır.".to_string(), "System logs. Uses journalctl --vacuum.".to_string());
        m.insert("Paket yöneticisi önbelleği".to_string(), "Package manager cache".to_string());
        m.insert("Paket yöneticisinin indirme önbelleği.".to_string(), "Package manager download cache.".to_string());
        m.insert("Açılışta çalışan masaüstü uygulamaları (XDG autostart). Onay kutusunu kapatınca devre dışı kalır.".to_string(), "Desktop apps that run at startup (XDG autostart). Unchecking disables them.".to_string());
        m.insert("Aktif".to_string(), "Enabled".to_string());
        m.insert("Komut".to_string(), "Command".to_string());
        m.insert("RAM: <b>{used}</b> / {total} &nbsp;|&nbsp; Disk: <b>{dused}</b> / {dtotal} &nbsp;|&nbsp; Süreç: <b>{procs}</b> &nbsp;|&nbsp; Yük: {l1:.2f} {l2:.2f} {l3:.2f}".to_string(), "RAM: <b>{used}</b> / {total} &nbsp;|&nbsp; Disk: <b>{dused}</b> / {dtotal} &nbsp;|&nbsp; Processes: <b>{procs}</b> &nbsp;|&nbsp; Load: {l1:.2f} {l2:.2f} {l3:.2f}".to_string());
        m.insert("<b>En çok bellek kullanan süreçler</b>".to_string(), "<b>Top memory-using processes</b>".to_string());
        m.insert("PID".to_string(), "PID".to_string());
        m.insert("Kullanıcı".to_string(), "User".to_string());
        m.insert("Seçili süreci sonlandır (SIGTERM)".to_string(), "Terminate selected process (SIGTERM)".to_string());
        m.insert("Dil".to_string(), "Language".to_string());
        m.insert("Görünüm".to_string(), "View".to_string());
        m.insert("Hakkında".to_string(), "About".to_string());
        m.insert("Toplam {n} öneri terminalde sırayla çalıştırılacak.".to_string(), "{n} recommendations will be run in order in a terminal.".to_string());
        m.insert("Dil değiştirildi.".to_string(), "Language changed.".to_string());
        m.insert("Abrek Optimizer / CachyOS bakım ve oyun performansı aracı.".to_string(), "Abrek Optimizer / CachyOS maintenance and gaming performance tool.".to_string());
        m.insert("CPU".to_string(), "CPU".to_string());
        m.insert("RAM".to_string(), "RAM".to_string());
        m.insert("Swap".to_string(), "Swap".to_string());
        m.insert("Disk /".to_string(), "Disk /".to_string());
        m.insert("Onay".to_string(), "Confirm".to_string());
        m.insert("Seçili süreçlere SIGTERM gönderilsin mi?".to_string(), "Send SIGTERM to the selected processes?".to_string());
        m.insert("CPU & Güç".to_string(), "CPU & Power".to_string());
        m.insert("Uygula".to_string(), "Apply".to_string());
        m.insert("Uygula (AMD EPP)".to_string(), "Apply (AMD EPP)".to_string());
        m.insert("Uygula (kalıcı)".to_string(), "Apply (persistent)".to_string());
        m.insert("Uygula (oturum)".to_string(), "Apply (session)".to_string());
        m.insert("Governor:".to_string(), "Governor:".to_string());
        m.insert("AMD EPP:".to_string(), "AMD EPP:".to_string());
        m.insert("Güç profili (PPD):".to_string(), "Power profile (PPD):".to_string());
        m.insert("AMD 3D V-Cache:".to_string(), "AMD 3D V-Cache:".to_string());
        m.insert("Sched-ext (CachyOS scheduler)".to_string(), "Sched-ext (CachyOS scheduler)".to_string());
        m.insert("Scheduler:".to_string(), "Scheduler:".to_string());
        m.insert("Etkinleştir (Gaming)".to_string(), "Enable (Gaming)".to_string());
        m.insert("Kapat".to_string(), "Off".to_string());
        m.insert("Aç".to_string(), "On".to_string());
        m.insert("<i>Not: 2026/05 itibariyle hybrid CPU'larda <b>scx_bpfland Gaming</b> en stabil seçenek. scx_lavd'da bilinen bellek sızıntısı (#3340) var.</i>".to_string(), "<i>Note: as of 2026/05, on hybrid CPUs <b>scx_bpfland Gaming</b> is the most stable option. scx_lavd has a known memory leak (#3340).</i>".to_string());
        m.insert("Bellek".to_string(), "Memory".to_string());
        m.insert("Swappiness:".to_string(), "Swappiness:".to_string());
        m.insert("vm.max_map_count = 1048576 (kalıcı)".to_string(), "vm.max_map_count = 1048576 (persistent)".to_string());
        m.insert("Transparent Hugepage:".to_string(), "Transparent Hugepage:".to_string());
        m.insert("Ağ (online oyun gecikmesi)".to_string(), "Network (online gaming latency)".to_string());
        m.insert("TCP BBR + fq qdisc aktif et (kalıcı)".to_string(), "Enable TCP BBR + fq qdisc (persistent)".to_string());
        m.insert("GPU".to_string(), "GPU".to_string());
        m.insert("NVIDIA: Prefer Maximum Performance (oturum)".to_string(), "NVIDIA: Prefer Maximum Performance (session)".to_string());
        m.insert("AMD GPU: performance level = high".to_string(), "AMD GPU: performance level = high".to_string());
        m.insert("AMD GPU: auto'ya döndür".to_string(), "Return AMD GPU to auto".to_string());
        m.insert("KDE / KWin Compositor".to_string(), "KDE / KWin Compositor".to_string());
        m.insert("Compositing'i askıya al (Shift+Alt+F12 eşdeğeri)".to_string(), "Suspend compositing (equivalent to Shift+Alt+F12)".to_string());
        m.insert("Compositing'i geri aç".to_string(), "Resume compositing".to_string());
        m.insert("AllowTearing açık (VRR / düşük gecikme)".to_string(), "AllowTearing on (VRR / low latency)".to_string());
        m.insert("AllowTearing kapalı".to_string(), "AllowTearing off".to_string());
        m.insert("Eksik paketleri kur (CachyOS / Arch)".to_string(), "Install missing packages (CachyOS / Arch)".to_string());
        m.insert("cachyos-gaming-meta + cachyos-gaming-applications".to_string(), "cachyos-gaming-meta + cachyos-gaming-applications".to_string());
        m.insert("scx-scheds + scx_loader".to_string(), "scx-scheds + scx_loader".to_string());
        m.insert("gamemode + gamescope + mangohud".to_string(), "gamemode + gamescope + mangohud".to_string());
        m.insert("ananicy-cpp (oyun süreçlerine otomatik öncelik)".to_string(), "ananicy-cpp (automatic priority for game processes)".to_string());
        m.insert("proton-cachyos (Steam'de seçilebilir hale gelir)".to_string(), "proton-cachyos (becomes selectable in Steam)".to_string());
        m.insert("Servisler".to_string(), "Services".to_string());
        m.insert("Kernel".to_string(), "Kernel".to_string());
        m.insert("Kernel paketi".to_string(), "Kernel package".to_string());
        m.insert("CPU sürücüsü".to_string(), "CPU driver".to_string());
        m.insert("Governor".to_string(), "Governor".to_string());
        m.insert("AMD EPP".to_string(), "AMD EPP".to_string());
        m.insert("Güç profili (PPD)".to_string(), "Power profile (PPD)".to_string());
        m.insert("Çalışan SCX".to_string(), "Running SCX".to_string());
        m.insert("scx_loader servisi".to_string(), "scx_loader service".to_string());
        m.insert("TCP congestion".to_string(), "TCP congestion".to_string());
        m.insert("Swappiness".to_string(), "Swappiness".to_string());
        m.insert("vm.max_map_count".to_string(), "vm.max_map_count".to_string());
        m.insert("Transparent Hugepage".to_string(), "Transparent Hugepage".to_string());
        m.insert("zram / zswap".to_string(), "zram / zswap".to_string());
        m.insert("AMD 3D V-Cache modu".to_string(), "AMD 3D V-Cache mode".to_string());
        m.insert("Mitigations off".to_string(), "Mitigations off".to_string());
        m.insert("Oturum tipi".to_string(), "Session type".to_string());
        m.insert("Paketler".to_string(), "Packages".to_string());
        m.insert("(kapalı)".to_string(), "(off)".to_string());
        m.insert("aktif".to_string(), "on".to_string());
        m.insert("kapalı".to_string(), "off".to_string());
        m.insert("EVET".to_string(), "YES".to_string());
        m.insert("hayır".to_string(), "no".to_string());
        m.insert("<b>✓ Sistem zaten optimize görünüyor.</b><br/>Oyunu başlatırken Steam launch options'a <code>game-performance %command%</code> eklemeyi unutmayın.".to_string(), "<b>The system already looks optimized.</b><br/>When launching the game, don't forget to add <code>game-performance %command%</code> to the Steam launch options.".to_string());
        m.insert("<b>Şu öneriler uygulanabilir:</b><br/>".to_string(), "<b>The following recommendations can be applied:</b><br/>".to_string());
        m.insert("Mesa shader cache".to_string(), "Mesa shader cache".to_string());
        m.insert("Mesa (AMD/Intel) Vulkan/GL shader önbelleği. Silinince ilk açılışta yeniden derlenir.".to_string(), "Mesa (AMD/Intel) Vulkan/GL shader cache. Recompiled on first launch after deletion.".to_string());
        m.insert("NVIDIA shader cache".to_string(), "NVIDIA shader cache".to_string());
        m.insert("NVIDIA GL/CUDA shader önbelleği. Eski sürücüden kalanlar problem yapabilir.".to_string(), "NVIDIA GL/CUDA shader cache. Leftovers from old drivers can cause problems.".to_string());
        m.insert("Steam shader cache".to_string(), "Steam shader cache".to_string());
        m.insert("Steam'in oyun başına Vulkan pipeline cache'i. Büyür; problem yaratırsa silin.".to_string(), "Per-game Vulkan pipeline cache from Steam. Grows large; delete if it causes issues.".to_string());
        m.insert("DXVK / VKD3D shader cache".to_string(), "DXVK / VKD3D shader cache".to_string());
        m.insert("Wine/Proton DirectX→Vulkan çevirici shader cache'i.".to_string(), "Wine/Proton DirectX→Vulkan translation shader cache.".to_string());
        m.insert("Discord cache".to_string(), "Discord cache".to_string());
        m.insert("Discord uygulamasının disk önbelleği.".to_string(), "Discord's on-disk cache.".to_string());
        m.insert("Lutris / Heroic / Bottles cache".to_string(), "Lutris / Heroic / Bottles cache".to_string());
        m.insert("Oyun launcher'larının önbellekleri.".to_string(), "Game launchers' caches.".to_string());
        m.insert("CPU %".to_string(), "CPU %".to_string());
        m.insert("RAM %".to_string(), "RAM %".to_string());
        m.insert("✓".to_string(), "✓".to_string());
        m.insert("Özet".to_string(), "Summary".to_string());
        m.insert("Geçmiş".to_string(), "History".to_string());
        m.insert("Zaman".to_string(), "Time".to_string());
        m.insert("İşlem".to_string(), "Action".to_string());
        m.insert("Durum".to_string(), "Status".to_string());
        m.insert("Kaynak".to_string(), "Source".to_string());
        m.insert("Ara...".to_string(), "Search...".to_string());
        m.insert("systemd user servislerini de göster".to_string(), "Also show systemd user services".to_string());
        m.insert("Açılışta çalışan öğeler: XDG autostart girdileri ve kullanıcı systemd servisleri. Onay kutusunu kapatınca devre dışı kalır.".to_string(), "Startup items: XDG autostart entries and systemd user services. Unchecking disables them.".to_string());
        m.insert("Profiller".to_string(), "Profiles".to_string());
        m.insert("Profil:".to_string(), "Profile:".to_string());
        m.insert("Mevcut durumu kaydet".to_string(), "Save current state".to_string());
        m.insert("Sil".to_string(), "Delete".to_string());
        m.insert("Profil adı".to_string(), "Profile name".to_string());
        m.insert("Profil adı:".to_string(), "Profile name:".to_string());
        m.insert("'{name}' profili uygulanacak. Emin misiniz?".to_string(), "Apply profile '{name}'. Continue?".to_string());
        m.insert("Kayıtlı profil yok.".to_string(), "No saved profiles.".to_string());
        m.insert("Bu profilde uygulanacak ayar yok.".to_string(), "This profile has no settings to apply.".to_string());
        m.insert("Önce 'Durumu yenile' ile durum okunmalı.".to_string(), "First refresh the status to read the current state.".to_string());
        m.insert("Profil".to_string(), "Profile".to_string());
        m.insert("Öneriler uygulanıyor".to_string(), "Applying recommendations".to_string());
        m.insert("Temizlik tamamlandı".to_string(), "Cleanup finished".to_string());
        m.insert("{size} boşaltıldı ({n} hedef)".to_string(), "{size} freed ({n} targets)".to_string());
        m.insert("İşlem tamamlandı".to_string(), "Operation finished".to_string());
        m.insert("Paket kaldırma".to_string(), "Package removal".to_string());
        m.insert("Yetim paketler".to_string(), "Orphan packages".to_string());
        m.insert("Paket önbelleği".to_string(), "Package cache".to_string());
        m.insert("'{label}' root ile temizlenecek. Emin misiniz?".to_string(), "Clean '{label}' as root. Continue?".to_string());
        m.insert("↗ {label}: uygulamada çalıştırıldı (root)".to_string(), "↗ {label}: ran in-app (root)".to_string());
        m.insert("Journal log'ları 7 güne indirilecek. Emin misiniz?".to_string(), "Trim journal logs to 7 days. Continue?".to_string());
        m.insert("Journal vacuum".to_string(), "Journal vacuum".to_string());
        m.insert("<b>Sağlık skoru: {score}/100</b> — {crit} kritik, {warn} uyarı önerisi var.".to_string(), "<b>Health score: {score}/100</b> — {crit} critical, {warn} warning recommendations.".to_string());
        m.insert("Sağlık skoru: hesaplanıyor...".to_string(), "Health score: calculating...".to_string());
        m.insert("<b>Sağlık skoru:</b> hesaplanıyor...".to_string(), "<b>Health score:</b> calculating...".to_string());
        m.insert("zram kur (RAM/2, lz4)".to_string(), "Install zram (RAM/2, lz4)".to_string());
        m.insert("PipeWire RT önceliği ver".to_string(), "Give PipeWire RT priority".to_string());
        m.insert("Geri Al (varsayılanlara dön)".to_string(), "Revert (back to defaults)".to_string());
        m.insert("Abrek sysctl ayarlarını kaldır + eski değerleri geri yükle".to_string(), "Remove Abrek sysctl settings + restore old values".to_string());
        m.insert("Governor: schedutil".to_string(), "Governor: schedutil".to_string());
        m.insert("EPP: balance_performance".to_string(), "EPP: balance_performance".to_string());
        m.insert("Güç profili: balanced".to_string(), "Power profile: balanced".to_string());
        m.insert("THP: madvise".to_string(), "THP: madvise".to_string());
        m.insert("Swappiness: 60".to_string(), "Swappiness: 60".to_string());
        m.insert("scx scheduler'i kapat".to_string(), "Disable scx scheduler".to_string());
        m.insert("Uygulama sonrası sağlık skoru: <b>{s}/100</b> ({sign}{d})".to_string(), "Health score after applying: <b>{s}/100</b> ({sign}{d})".to_string());
        m.insert("Optimizasyon skoru".to_string(), "Optimization score".to_string());
        m.insert("Disk Analizi".to_string(), "Disk Analyzer".to_string());
        m.insert("Rapor".to_string(), "Report".to_string());
        m.insert("Raporu yenile".to_string(), "Refresh report".to_string());
        m.insert("Tara".to_string(), "Scan".to_string());
        m.insert("Yol".to_string(), "Path".to_string());
        m.insert("En büyük klasörler (du ile hızlı tarama; root gerekmez, ev dizini + sistem önbellekleri).".to_string(), "Largest folders (fast du scan; no root needed; home + system caches).".to_string());
        m.insert("Önce tarama yapın.".to_string(), "Run a scan first.".to_string());
        m.insert("Akıllı seçim (≥50MB, root'suz)".to_string(), "Smart select (≥50MB, no root)".to_string());
        m.insert("Akıllı seçim: {n} hedef işaretlendi (≥50MB, root'suz).".to_string(), "Smart select: {n} targets checked (≥50MB, no root).".to_string());
        m.insert("Sistem Raporu".to_string(), "System Report".to_string());
        m.insert("Son işlemler".to_string(), "Recent actions".to_string());
        m.insert("Öneriler".to_string(), "Recommendations".to_string());
        m.insert("(kayıt yok)".to_string(), "(no records)".to_string());
        m.insert("✓ Öneri yok — sistem optimize görünüyor.".to_string(), "✓ No recommendations — system looks optimized.".to_string());
        m.insert("Sağlık skoru".to_string(), "Health score".to_string());
        m.insert("Güç profili".to_string(), "Power profile".to_string());
        m.insert("Trend (son örnekler)".to_string(), "Trend (latest samples)".to_string());
        m.insert("(henüz örnek yok)".to_string(), "(no samples yet)".to_string());
        m.insert("Benchmark çalıştır (~8sn)".to_string(), "Run benchmark (~8s)".to_string());
        m.insert("Benchmark sonuçları burada görünür...".to_string(), "Benchmark results will appear here...".to_string());
        m.insert("Benchmark başladı...".to_string(), "Benchmark started...".to_string());
        m.insert("CPU ~{cpu:,.0f} op/s | Bellek kopyalama ~{mem:.1f} GB/s | Disk yazma ~{disk:.0f} MB/s".to_string(), "CPU ~{cpu:,.0f} op/s | Memory copy ~{mem:.1f} GB/s | Disk write ~{disk:.0f} MB/s".to_string());
        m.insert("Açık kalma: <b>{up}</b> &nbsp;|&nbsp; CPU: {cpu:.0f}°C &nbsp;|&nbsp; RAM: <b>{used}</b> / {total} &nbsp;|&nbsp; Disk: <b>{dused}</b> / {dtotal} &nbsp;|&nbsp; Süreç: <b>{procs}</b> &nbsp;|&nbsp; Yük: {l1:.2f}".to_string(), "Uptime: <b>{up}</b> &nbsp;|&nbsp; CPU: {cpu:.0f}°C &nbsp;|&nbsp; RAM: <b>{used}</b> / {total} &nbsp;|&nbsp; Disk: <b>{dused}</b> / {dtotal} &nbsp;|&nbsp; Processes: <b>{procs}</b> &nbsp;|&nbsp; Load: {l1:.2f}".to_string());
        m.insert("Süreç ara:".to_string(), "Search processes:".to_string());
        m.insert("Ad veya PID...".to_string(), "Name or PID...".to_string());
        m.insert("Raporu kaydet...".to_string(), "Save report...".to_string());
        m.insert("Rapor kaydedildi".to_string(), "Report saved".to_string());
        m.insert("Abrek Optimizer — Sistem ve Oyun Performansı".to_string(), "Abrek Optimizer — System and Game Performance".to_string());
        m.insert("Sistem ve Oyun Performansı".to_string(), "System and Game Performance".to_string());
        m.insert("Oyun Profilleri".to_string(), "Game Profiles".to_string());
        m.insert("Steam oyunlarınız için hazır performans profilleri".to_string(), "Ready-made performance profiles for your Steam games".to_string());
        m.insert("Oyun ara... (ad, tür, AppID)".to_string(), "Search games... (name, genre, AppID)".to_string());
        m.insert("Tümü".to_string(), "All".to_string());
        m.insert("Kurulu oyunlar".to_string(), "Installed games".to_string());
        m.insert("Yerel Linux".to_string(), "Native Linux".to_string());
        m.insert("Yerel / Proton".to_string(), "Native / Proton".to_string());
        m.insert("Proton".to_string(), "Proton".to_string());
        m.insert("6 GB VRAM".to_string(), "6 GB VRAM".to_string());
        m.insert("8 GB VRAM".to_string(), "8 GB VRAM".to_string());
        m.insert("12 GB+ VRAM".to_string(), "12 GB+ VRAM".to_string());
        m.insert("Kütüphaneyi yenile".to_string(), "Refresh library".to_string());
        m.insert("Steam kütüphanesini (kurulu oyunlar, shader önbellekleri) ve sistem durumunu yeniden tarar".to_string(), "Rescans the Steam library (installed games, shader caches) and system status".to_string());
        m.insert("Kurulu".to_string(), "Installed".to_string());
        m.insert("Kurulu değil".to_string(), "Not installed".to_string());
        m.insert("Gösterilecek oyun yok.".to_string(), "No games to show.".to_string());
        m.insert("Eşleşen oyun yok. Arama veya filtreyi değiştirin.".to_string(), "No matching games. Change the search or filter.".to_string());
        m.insert("Steam'de başlat".to_string(), "Launch in Steam".to_string());
        m.insert("Shader önbelleğini temizle".to_string(), "Clean shader cache".to_string());
        m.insert("Shader önbelleği bulunamadı".to_string(), "No shader cache found".to_string());
        m.insert("Shader önbelleği: {size}".to_string(), "Shader cache: {size}".to_string());
        m.insert("Silinecek shader önbelleği bulunamadı.".to_string(), "No shader cache to clean was found.".to_string());
        m.insert("'{name}' için {size} shader önbelleği ({n} dosya) silinecek. İlk açılışta yeniden derlenir. Devam edilsin mi?".to_string(), "'{name}': {size} of shader cache ({n} files) will be deleted. It is rebuilt on next launch. Continue?".to_string());
        m.insert("Kısmen tamamlandı".to_string(), "Partially completed".to_string());
        m.insert("{size} boşaltıldı, {n} dosya silinemedi:\n{errs}".to_string(), "{size} freed, {n} files could not be deleted:\n{errs}".to_string());
        m.insert("{size} shader önbelleği silindi. İlk açılışta yeniden derlenir.".to_string(), "{size} of shader cache deleted. It is rebuilt on next launch.".to_string());
        m.insert("Başlatma Seçenekleri".to_string(), "Launch Options".to_string());
        m.insert("Steam → oyun → Özellikler → Başlatma Seçenekleri alanına yapıştırın. %command% tam olarak bir kez bulunmalı.".to_string(), "Paste into Steam → game → Properties → Launch Options. %command% must appear exactly once.".to_string());
        m.insert("Hazır reçete:".to_string(), "Preset:".to_string());
        m.insert("Önerilen (varsayılan)".to_string(), "Recommended (default)".to_string());
        m.insert("Bu oyun için önerilen varsayılan: moda ve yaygın donanıma göre seçilmiş sarmalayıcılar.".to_string(), "Recommended default for this game: wrappers chosen for its mode and common hardware.".to_string());
        m.insert("Kopyala".to_string(), "Copy".to_string());
        m.insert("Kopyalandı ✓".to_string(), "Copied ✓".to_string());
        m.insert("Kendi seçeneklerini oluştur".to_string(), "Build your own options".to_string());
        m.insert("PROTON_ENABLE_WAYLAND=1 — Proton Wayland sürücüsü".to_string(), "PROTON_ENABLE_WAYLAND=1 — Proton Wayland driver".to_string());
        m.insert("SDL_VIDEODRIVER=wayland — Yerel Wayland".to_string(), "SDL_VIDEODRIVER=wayland — Native Wayland".to_string());
        m.insert("LD_PRELOAD=\"\" — Steam overlay kapalı".to_string(), "LD_PRELOAD=\"\" — Steam overlay disabled".to_string());
        m.insert("Proton oyunlarını Wayland üzerinden çalıştırır (deneysel, genelde daha akıcı). Sorun olursa kapatın.".to_string(), "Runs Proton games through Wayland (experimental, usually smoother). Turn it off if you have issues.".to_string());
        m.insert("Yerel Linux oyunlarında SDL'yi Wayland sürücüsüne zorlar.".to_string(), "Forces SDL to use the Wayland driver in native Linux games.".to_string());
        m.insert("Steam/Discord overlay kancasını kaldırır. Overlay çalışmaz ama bazı sistemlerde stutter azalır.".to_string(), "Removes the Steam/Discord overlay hook. The overlay stops working, but stutter may decrease on some systems.".to_string());
        m.insert("Sarmalayıcılar %command% öncesine kanonik sırayla eklenir.".to_string(), "Wrappers are added before %command% in canonical order.".to_string());
        m.insert("Oyun argümanları:".to_string(), "Game arguments:".to_string());
        m.insert("Gamescope argümanları:".to_string(), "Gamescope arguments:".to_string());
        m.insert("Yalnızca Gamescope işaretliyken kullanılır (ör. -f, -W 2560 -H 1440)".to_string(), "Only used when Gamescope is checked (e.g. -f, -W 2560 -H 1440)".to_string());
        m.insert("Sonuç:".to_string(), "Result:".to_string());
        m.insert("Sıfırla".to_string(), "Reset".to_string());
        m.insert("Sistem Optimizasyonları (bu oyun için)".to_string(), "System Optimizations (for this game)".to_string());
        m.insert("Sistem durumu okunuyor...".to_string(), "Reading system status...".to_string());
        m.insert("Sistem durumu okunamadı: {err}".to_string(), "Could not read system status: {err}".to_string());
        m.insert("{ok} uygun · {needed} uygulanmalı · {manual} manuel".to_string(), "{ok} OK · {needed} to apply · {manual} manual".to_string());
        m.insert("Eksikleri uygula ({n})".to_string(), "Apply missing ({n})".to_string());
        m.insert("Uygulanması gereken tüm tweak'leri önizleyip tek seferde çalıştırır".to_string(), "Previews and runs every pending tweak in one go".to_string());
        m.insert("Bu oyun için bu makinede uygulanabilir tweak yok.".to_string(), "No applicable tweaks for this game on this machine.".to_string());
        m.insert("✓ Tamam".to_string(), "✓ Done".to_string());
        m.insert("Manuel / oturumluk".to_string(), "Manual / per-session".to_string());
        m.insert("Uygulanmalı".to_string(), "Should apply".to_string());
        m.insert("Uygulanacak komut yok.".to_string(), "No command to apply.".to_string());
        m.insert("Uygulama Planı".to_string(), "Apply Plan".to_string());
        m.insert("'{title}' uygulanacak. Emin misiniz?".to_string(), "'{title}' will be applied. Are you sure?".to_string());
        m.insert("Toplam {n} ayar terminalde sırayla uygulanacak.".to_string(), "{n} settings in total will be applied sequentially in a terminal.".to_string());
        m.insert("Oyun profili uygulanıyor: {name}".to_string(), "Applying game profile: {name}".to_string());
        m.insert("Grafik Ayarları".to_string(), "Graphics Settings".to_string());
        m.insert("Donanım kademesi:".to_string(), "Hardware tier:".to_string());
        m.insert("Donanım kademesi: {t}".to_string(), "Hardware tier: {t}".to_string());
        m.insert("VRAM kademesine göre aynı ayar için geçerli öneriyi gösterir; ortak ayarlar her zaman görünür.".to_string(), "Shows the recommendation for each setting by VRAM tier; shared settings are always visible.".to_string());
        m.insert("Ayar".to_string(), "Setting".to_string());
        m.insert("Kademe".to_string(), "Tier".to_string());
        m.insert("Değer".to_string(), "Value".to_string());
        m.insert("Neden".to_string(), "Why".to_string());
        m.insert("İpuçları".to_string(), "Tips".to_string());
        m.insert("Bilinen Sorunlar & Proton Notları".to_string(), "Known Issues & Proton Notes".to_string());
        m.insert("Proton notu".to_string(), "Proton note".to_string());
        m.insert("Kaynaklar".to_string(), "Sources".to_string());
        m.insert("Bellek & Ağ".to_string(), "Memory & Network".to_string());
        m.insert("GPU & Masaüstü".to_string(), "GPU & Desktop".to_string());
        m.insert("Araçlar & Servisler".to_string(), "Tools & Services".to_string());
        m.insert("Profiller & Snapshot".to_string(), "Profiles & Snapshots".to_string());
        m.insert("Anlık Görüntü (Snapshot) & Geri Yükle".to_string(), "Snapshot & Restore".to_string());
        m.insert("Optimizasyon uygulamadan önce mevcut sistem ayarlarını kaydedin. Sorun olursa tek tıkla önceki duruma dönün.".to_string(), "Save the current system settings before applying optimizations. If something goes wrong, restore the previous state with one click.".to_string());
        m.insert("Snapshot adı (boş = otomatik)".to_string(), "Snapshot name (empty = automatic)".to_string());
        m.insert("Snapshot Al".to_string(), "Take Snapshot".to_string());
        m.insert("Geri Yükle".to_string(), "Restore".to_string());
        m.insert("Listeyi Yenile".to_string(), "Refresh List".to_string());
        m.insert("Snapshot:".to_string(), "Snapshot:".to_string());
        m.insert("Snapshot alındı".to_string(), "Snapshot taken".to_string());
        m.insert("Snapshot geri yükleme".to_string(), "Snapshot restore".to_string());
        m.insert("Lütfen bir snapshot seçin.".to_string(), "Please select a snapshot.".to_string());
        m.insert("'{name}' snapshot'ına geri dönülecek. Emin misiniz?\n\n".to_string(), "Will restore to snapshot '{name}'. Are you sure?\n\n".to_string());
        m.insert("'{name}' snapshot'ı silinsin mi?".to_string(), "Delete snapshot '{name}'?".to_string());
        m.insert("Canlı Durum".to_string(), "Live Status".to_string());
        m.insert("Hesaplanıyor...".to_string(), "Calculating...".to_string());
        m.insert("{n} kritik".to_string(), "{n} critical".to_string());
        m.insert("{n} uyarı".to_string(), "{n} warning".to_string());
        m.insert("{n} bilgi".to_string(), "{n} info".to_string());
        m.insert("Kritik veya uyarı yok".to_string(), "No critical or warning items".to_string());
        m.insert("Kritik:".to_string(), "Critical:".to_string());
        m.insert("Uyarılar:".to_string(), "Warnings:".to_string());
        m.insert("Bilgi:".to_string(), "Info:".to_string());
        m.insert("+{n} öneri daha…".to_string(), "+{n} more suggestions…".to_string());
        m.insert("Önerileri gör →".to_string(), "View suggestions →".to_string());
        m.insert("Oyun Modu → Öneriler sekmesini açar".to_string(), "Opens Game Mode → Recommendations tab".to_string());
        m.insert("Puan = 100 − 15×kritik − 5×uyarı. Ayrıntılar için tıklayın.".to_string(), "Score = 100 − 15×critical − 5×warning. Click for details.".to_string());
        m.insert("'{label}' için güvenli root işlemi tanımlı değil.".to_string(), "'{label}' has no safe root operation defined.".to_string());
        m.insert("Eski journal log'ları temizlendi.".to_string(), "Old journal logs cleaned.".to_string());
        m.insert("↗ {label}: terminalde başlatıldı (root)".to_string(), "↗ {label}: started in terminal (root)".to_string());
        m.insert("✓ {label}: temizlendi (root)".to_string(), "✓ {label}: cleaned (root)".to_string());
        m.insert("✗ {label}: temizlenemedi (root)".to_string(), "✗ {label}: could not be cleaned (root)".to_string());
        m.insert("Doctor".to_string(), "Doctor".to_string());
        m.insert("Sistem sağlık denetimi: eksikler, çakışmalar ve güvenlik kontrolleri".to_string(), "System health check: missing items, conflicts and security checks".to_string());
        m.insert("JSON kopyala".to_string(), "Copy JSON".to_string());
        m.insert("Denetle".to_string(), "Run check".to_string());
        m.insert("Henüz denetim çalıştırılmadı.".to_string(), "No check has been run yet.".to_string());
        m.insert("Denetim için 'Denetle' düğmesine basın.".to_string(), "Press 'Run check' to start the check.".to_string());
        m.insert("Denetleniyor...".to_string(), "Checking...".to_string());
        m.insert("Denetim çalıştırılamadı: {e}".to_string(), "Could not run check: {e}".to_string());
        m.insert("Sistemde {n} hata bulundu.".to_string(), "Found {n} errors on the system.".to_string());
        m.insert("Sistemde {n} uyarı var.".to_string(), "There are {n} warnings on the system.".to_string());
        m.insert("Sistem sağlıklı görünüyor.".to_string(), "The system looks healthy.".to_string());
        m.insert("✓ {ok} tamam · ! {warn} uyarı · ✗ {err} hata · i {info} bilgi".to_string(), "✓ {ok} OK · ! {warn} warnings · ✗ {err} errors · i {info} info".to_string());
        m.insert("Tamam".to_string(), "OK".to_string());
        m.insert("'{name}' profili uygulanacak. Önce otomatik snapshot alınır. Emin misiniz?".to_string(), "Profile '{name}' will be applied. An automatic snapshot is taken first. Are you sure?".to_string());
        m.insert("'{name}' snapshot'ına geri dönülecek. Önce mevcut durumun otomatik snapshot'ı alınacak. Emin misiniz?\n\n".to_string(), "Will restore to snapshot '{name}'. An automatic snapshot of the current state is taken first. Are you sure?\n\n".to_string());
        m.insert("Değişiklik algılanmadı.".to_string(), "No changes detected.".to_string());
        m.insert("Geri alma öncesi".to_string(), "Before undo".to_string());
        m.insert("Geri alınabilir kayıtlı bir işlem yok.".to_string(), "No revertible operation recorded.".to_string());
        m.insert("Geri yüklenecek ayar yok.".to_string(), "No settings to restore.".to_string());
        m.insert("Snapshot geri yükleme: {name}".to_string(), "Snapshot restore: {name}".to_string());
        m.insert("Snapshot yüklenemedi.".to_string(), "Could not load snapshot.".to_string());
        m.insert("Son işlem geri alınacak: {desc}\nGeri alma noktası: {name}\n\nMevcut durumun otomatik snapshot'ı da alınacak. Emin misiniz?".to_string(), "Last operation will be undone: {desc}\nRestore point: {name}\n\nAn automatic snapshot of the current state will also be taken. Are you sure?".to_string());
        m.insert("Son işlem ve geri alma".to_string(), "Last operation and undo".to_string());
        m.insert("Son işlem: {desc} ({ts})\nGeri alma noktası: {name}".to_string(), "Last operation: {desc} ({ts})\nRestore point: {name}".to_string());
        m.insert("Son işlemi geri al".to_string(), "Undo last operation".to_string());
        m.insert("Toplam {n} öneri uygulanacak. Önce otomatik snapshot alınır; adımlar tek tek gösterilir ve ilk hatada durulur.".to_string(), "{n} recommendations will be applied. An automatic snapshot is taken first; steps are shown one by one and stop on the first error.".to_string());
        m.insert("Uygulanacak komut yok (sadece bilgi önerileri).".to_string(), "No commands to apply (info-only recommendations).".to_string());
        m.insert("Uygulanan değişiklikler:".to_string(), "Applied changes:".to_string());
        m.insert("okunamadı".to_string(), "unreadable".to_string());
        m.insert("Önerileri uygula".to_string(), "Apply recommendations".to_string());
        m.insert("Oturumluk".to_string(), "Session".to_string());
        m.insert("Kalıcı".to_string(), "Persistent".to_string());
        m.insert("Oturumluk öneriler".to_string(), "Session recommendations".to_string());
        m.insert("Kalıcı öneriler".to_string(), "Persistent recommendations".to_string());
        m.insert("Oturumluk önerileri uygula ({n})".to_string(), "Apply session recommendations ({n})".to_string());
        m.insert("Kalıcı önerileri uygula ({n})".to_string(), "Apply persistent recommendations ({n})".to_string());
        m.insert("{session} oturumluk, {persistent} kalıcı, {info} bilgi".to_string(), "{session} session, {persistent} persistent, {info} info".to_string());
        m.insert("Oturumluk: bu oturumda etkin, yeniden başlatmada sıfırlanır.".to_string(), "Session: active for this session, resets on reboot.".to_string());
        m.insert("Kalıcı: yapılandırmaya yazılır, yeniden başlatmada korunur.".to_string(), "Persistent: written to configuration, survives reboot.".to_string());
        m.insert("İşlem terminalde çalıştırıldı; tamamlanınca 'Durumu yenile'ye basın.".to_string(), "Operation was started in a terminal; press 'Refresh status' when it finishes.".to_string());
        m.insert("Abrek Optimizer sarmalayıcısı — oyun açılırken profili/tweak'leri uygula, çıkışta geri al".to_string(), "Abrek Optimizer wrapper — apply profile/tweaks on game launch, restore on exit".to_string());
        m.insert("Başlatma seçeneklerine 'abrek-optimizer --game {appid}' ekler. Oyun başlarken sistem ayarları oturumluk uygulanır, oyun kapanınca eski haline döner.".to_string(), "Adds 'abrek-optimizer --game {appid}' to launch options. System settings are applied for the session when the game starts and restored when it exits.".to_string());
        m.insert("Oyun tweak'i: {title}".to_string(), "Game tweak: {title}".to_string());
        m.insert("Toplam {n} ayar uygulanacak. Önce otomatik snapshot alınır; adımlar tek tek gösterilir ve ilk hatada durulur.".to_string(), "{n} settings will be applied. An automatic snapshot is taken first; steps are shown one by one and stop on the first error.".to_string());
        m.insert("Detay".to_string(), "Detail".to_string());
        m.insert("Alt sayfa".to_string(), "Subpage".to_string());
        m.insert("Ara...  Ctrl+K".to_string(), "Search...  Ctrl+K".to_string());
        m.insert("Ayarlar".to_string(), "Settings".to_string());
        m.insert("Açıkken uygulama başlangıcında en fazla günde bir kez GitHub Releases denetlenir. Varsayılan: kapalı.".to_string(), "When enabled, GitHub Releases is checked at most once per day on startup. Default: off.".to_string());
        m.insert("Doctor denetimini çalıştır".to_string(), "Run Doctor check".to_string());
        m.insert("GitHub Releases".to_string(), "GitHub Releases".to_string());
        m.insert("Güncel sürümü kullanıyorsunuz (en son: {tag}).".to_string(), "You are using the latest version (latest: {tag}).".to_string());
        m.insert("Güncelleme denetimi açıldı.".to_string(), "Update check enabled.".to_string());
        m.insert("Güncelleme denetimi başarısız: {e}".to_string(), "Update check failed: {e}".to_string());
        m.insert("Güncelleme denetimi kapatıldı.".to_string(), "Update check disabled.".to_string());
        m.insert("Güncelleme denetimi zaten çalışıyor...".to_string(), "Update check is already running...".to_string());
        m.insert("Güncelleme denetimini aç (GitHub Releases)".to_string(), "Enable update check (GitHub Releases)".to_string());
        m.insert("Güncelleme denetimini aç/kapat".to_string(), "Enable/disable update check".to_string());
        m.insert("Güncelleme denetlenemedi".to_string(), "Could not check for updates".to_string());
        m.insert("Güncelleme denetleniyor...".to_string(), "Checking for updates...".to_string());
        m.insert("Güncelleme mevcut".to_string(), "Update available".to_string());
        m.insert("Güncelleme yok".to_string(), "No update".to_string());
        m.insert("Güncelleme yok (en son: {tag}).".to_string(), "No update (latest: {tag}).".to_string());
        m.insert("Güncellemeleri denetle".to_string(), "Check for updates".to_string());
        m.insert("Hızlı ara...".to_string(), "Quick search...".to_string());
        m.insert("Komutlar".to_string(), "Commands".to_string());
        m.insert("Mevcut sürüm".to_string(), "Current version".to_string());
        m.insert("Oyun profili".to_string(), "Game profile".to_string());
        m.insert("Oyunlar".to_string(), "Games".to_string());
        m.insert("Sayfalar".to_string(), "Pages".to_string());
        m.insert("Sekme · {sc}".to_string(), "Tab · {sc}".to_string());
        m.insert("Sekmeler, oyunlar ve komutlar arasında hızlı arama (Ctrl+K)".to_string(), "Quick search across tabs, games and commands (Ctrl+K)".to_string());
        m.insert("Sistem sağlık denetimi".to_string(), "System health check".to_string());
        m.insert("Sürüm sayfasını aç".to_string(), "Open release page".to_string());
        m.insert("Yeni sürüm mevcut".to_string(), "Update available".to_string());
        m.insert("Yeni sürüm mevcut: {tag}".to_string(), "Update available: {tag}".to_string());
        m.insert("İşlem hata ile durdu.".to_string(), "Operation stopped with an error.".to_string());
        m.insert("İşlem tamamlandı.".to_string(), "Operation completed.".to_string());
        m.insert("<b>Zaman serisi (CPU / RAM / GPU)</b>".to_string(), "<b>Time series (CPU / RAM / GPU)</b>".to_string());
        m.insert("Ağ: ↓{dr} ↑{ur} &nbsp;|&nbsp; Disk I/O: R {rr} W {wr}".to_string(), "Network: ↓{dr} ↑{ur} &nbsp;|&nbsp; Disk I/O: R {rr} W {wr}".to_string());
        m.insert("RAM: <b>{used}</b> / {total} &nbsp;|&nbsp; Disk: <b>{dused}</b> / {dtotal} &nbsp;|&nbsp; Süreç: <b>{procs}</b> &nbsp;|&nbsp; Yük: {l1:.2f} {l2:.2f} {l3:.2f} &nbsp;|&nbsp; CPU: {freq:.0f} MHz".to_string(), "RAM: <b>{used}</b> / {total} &nbsp;|&nbsp; Disk: <b>{dused}</b> / {dtotal} &nbsp;|&nbsp; Processes: <b>{procs}</b> &nbsp;|&nbsp; Load: {l1:.2f} {l2:.2f} {l3:.2f} &nbsp;|&nbsp; CPU: {freq:.0f} MHz".to_string());
        m.insert("Hızlı Ara".to_string(), "Quick Search".to_string());
        m.insert("Sekme, oyun veya komut ara... (yazmaya başlayın)".to_string(), "Search tabs, games or commands... (start typing)".to_string());
        m.insert("Sonuç bulunamadı".to_string(), "No results found".to_string());
        m.insert("↑↓ seç · Enter aç · Esc kapat".to_string(), "↑↓ select · Enter open · Esc close".to_string());
        m.insert("1% low".to_string(), "1% low".to_string());
        m.insert("Değişim".to_string(), "Change".to_string());
        m.insert("Disk".to_string(), "Disk".to_string());
        m.insert("Eksik seçim".to_string(), "Missing selection".to_string());
        m.insert("FPS Karşılaştırma (MangoHud)".to_string(), "FPS Comparison (MangoHud)".to_string());
        m.insert("Gözat...".to_string(), "Browse...".to_string());
        m.insert("Karşılaştır".to_string(), "Compare".to_string());
        m.insert("Log okunamadı".to_string(), "Could not read log".to_string());
        m.insert("Logları tara".to_string(), "Scan logs".to_string());
        m.insert("MangoHud CSV (*.csv);;Tüm dosyalar (*)".to_string(), "MangoHud CSV (*.csv);;All files (*)".to_string());
        m.insert("MangoHud loglarını karşılaştırın: oyunu MangoHud ile (ör. başlatma seçeneğinde <code>mangohud %command%</code>) çalıştırıp MangoHud ayarlarında <code>output_folder</code> ve <code>log_interval</code> etkinleştirin. Oluşan CSV loglarını seçip ortalama FPS, 1% low ve minimum FPS değişimini görün.".to_string(), "Compare MangoHud logs: run the game with MangoHud (e.g. <code>mangohud %command%</code> in launch options) and enable <code>output_folder</code> and <code>log_interval</code> in MangoHud settings. Select the resulting CSV logs to see average FPS, 1% low and minimum FPS changes.".to_string());
        m.insert("Ortalama".to_string(), "Average".to_string());
        m.insert("Raporu kaydet".to_string(), "Save report".to_string());
        m.insert("Sonra".to_string(), "After".to_string());
        m.insert("Sonra (yeni log):".to_string(), "After (newer log):".to_string());
        m.insert("Sonraki MangoHud logu".to_string(), "Newer MangoHud log".to_string());
        m.insert("Sonuç".to_string(), "Result".to_string());
        m.insert("TCP".to_string(), "TCP".to_string());
        m.insert("Ölçüm".to_string(), "Metric".to_string());
        m.insert("Önce".to_string(), "Before".to_string());
        m.insert("Önce (eski log):".to_string(), "Before (older log):".to_string());
        m.insert("Önce ve sonra için iki MangoHud CSV logu seçin. 'Logları tara' veya 'Gözat...' kullanın.".to_string(), "Select two MangoHud CSV logs for before and after. Use 'Scan logs' or 'Browse...'.".to_string());
        m.insert("Önce: {b} ({bn} örnek, {bd:.1f} sn)  →  Sonra: {a} ({an} örnek, {ad:.1f} sn)".to_string(), "Before: {b} ({bn} samples, {bd:.1f} s)  →  After: {a} ({an} samples, {ad:.1f} s)".to_string());
        m.insert("Önceki MangoHud logu".to_string(), "Older MangoHud log".to_string());
        m.insert("İki log seçip 'Karşılaştır' düğmesine basın.".to_string(), "Select two logs and press 'Compare'.".to_string());
        m.insert("— MangoHud logu bulunamadı —".to_string(), "— No MangoHud log found —".to_string());
        m.insert("Ortalama FPS".to_string(), "Average FPS".to_string());
        m.insert("1% low FPS".to_string(), "1% low FPS".to_string());
        m.insert("Minimum FPS".to_string(), "Minimum FPS".to_string());
        m.insert("Maksimum FPS".to_string(), "Maximum FPS".to_string());
        m.insert("Örnek sayısı".to_string(), "Samples".to_string());
        m.insert("Süre".to_string(), "Duration".to_string());
        m.insert("GPU yükü".to_string(), "GPU load".to_string());
        m.insert("CPU yükü".to_string(), "CPU load".to_string());
        m.insert("belirgin kazanç".to_string(), "clear gain".to_string());
        m.insert("küçük kazanç".to_string(), "small gain".to_string());
        m.insert("gerileme".to_string(), "regression".to_string());
        m.insert("fark yok / ölçüm gürültüsü".to_string(), "no difference / measurement noise".to_string());
        m.insert("Adım".to_string(), "Step".to_string());
        m.insert("Ayrıcalıklı işlemler için kimlik doğrulama istenebilir...".to_string(), "Authentication may be requested for privileged operations...".to_string());
        m.insert("Ayrıcalıklı işlemler için pkexec tabanlı güvenli yardımcı (privhelper) kurulu değil.\n\nİşlemler terminalde sudo şifresiyle çalıştırılabilir. Güvenli ve uygulama içi kullanım için bir kez şunu çalıştırın:\n    ./install.sh --system-only\n\nTerminalde çalıştırılsın mı?".to_string(), "The pkexec-based secure privileged helper (privhelper) is not installed.\n\nOperations can be run in a terminal with sudo. For secure in-app execution, run once:\n    ./install.sh --system-only\n\nRun in a terminal?".to_string());
        m.insert("Ayrıcalıklı yardımcı (privhelper) veya pkexec bulunamadı. Kurmak için: ./install.sh --system-only".to_string(), "Privileged helper (privhelper) or pkexec not found. To install: ./install.sh --system-only".to_string());
        m.insert("Ayrıcalıklı yardımcı kurulu değil".to_string(), "Privileged helper is not installed".to_string());
        m.insert("Ayrıntı".to_string(), "Detail".to_string());
        m.insert("Bu işlem sistemde değişiklik yapacak. Emin misiniz?".to_string(), "This operation will change the system. Are you sure?".to_string());
        m.insert("Bu komut için ayrıcalıklı işlem tanımı eksik.".to_string(), "Privileged operation definition is missing for this command.".to_string());
        m.insert("Durdur".to_string(), "Stop".to_string());
        m.insert("Durduruluyor...".to_string(), "Stopping...".to_string());
        m.insert("Komut başlatılamadı (QProcess hatası {code}).".to_string(), "Could not start command (QProcess error {code}).".to_string());
        m.insert("Komut hata koduyla çıktı: {code}".to_string(), "Command exited with error code: {code}".to_string());
        m.insert("Komut çıktıları burada görünür...".to_string(), "Command output will appear here...".to_string());
        m.insert("Kullanıcı tarafından durduruldu.".to_string(), "Stopped by user.".to_string());
        m.insert("Sistem değişikliği".to_string(), "System change".to_string());
        m.insert("Snapshot alınamadı".to_string(), "Could not take snapshot".to_string());
        m.insert("Süreç başlatılamadı.".to_string(), "Could not start process.".to_string());
        m.insert("Tüm adımlar başarıyla tamamlandı.".to_string(), "All steps completed successfully.".to_string());
        m.insert("Uygulama öncesi otomatik snapshot alınamadı:\n{e}\n\nSnapshot olmadan devam edilsin mi?".to_string(), "Could not take automatic pre-apply snapshot:\n{e}\n\nContinue without a snapshot?".to_string());
        m.insert("Uygulama öncesi otomatik snapshot alındı: {name}".to_string(), "Automatic pre-apply snapshot taken: {name}".to_string());
        m.insert("Yapılacak işlem yok".to_string(), "Nothing to do".to_string());
        m.insert("Yardımcı başlatılamadı (QProcess hatası {code}).".to_string(), "Could not start helper (QProcess error {code}).".to_string());
        m.insert("Yardımcı bulunamadığı için atlandı.".to_string(), "Skipped because helper was not found.".to_string());
        m.insert("Yardımcı işlemi başarısız oldu.".to_string(), "Helper operation failed.".to_string());
        m.insert("Yardımcıdan geçerli sonuç alınamadı (kod {code}).".to_string(), "No valid result from helper (code {code}).".to_string());
        m.insert("bilinmeyen hata".to_string(), "unknown error".to_string());
        m.insert("işlem sonucu eksik".to_string(), "missing operation result".to_string());
        m.insert("tamamlandı".to_string(), "completed".to_string());
        m.insert("{title}: {ok}/{total} adım".to_string(), "{title}: {ok}/{total} steps".to_string());
        m.insert("Önce Durdur'a basın.".to_string(), "Press Stop first.".to_string());
        m.insert("Önceki hata nedeniyle atlandı.".to_string(), "Skipped due to previous error.".to_string());
        m.insert("İşlem tamamlanamadı; kalan adımlar atlandı.".to_string(), "Operation failed; remaining steps skipped.".to_string());
        m.insert("✓ {label}: {msg}".to_string(), "✓ {label}: {msg}".to_string());
        m.insert("✗ {label}: {msg}".to_string(), "✗ {label}: {msg}".to_string());
        m.insert("Oyun için gereksiz servisler".to_string(), "Unnecessary services for gaming".to_string());
        m.insert("Oyun oynarken ihtiyaç duymadığınız arka plan servislerini seçip kapatın. İşlemden önce otomatik snapshot alınır; istediğiniz zaman 'Son işlemi geri al' veya buradaki 'Seçilenleri aç' ile eski duruma dönebilirsiniz.".to_string(), "Select and disable background services you do not need while gaming. An automatic snapshot is taken first; you can return to the previous state anytime with 'Undo last operation' or 'Enable selected' here.".to_string());
        m.insert("Yazdırma servisleri (CUPS)".to_string(), "Printing services (CUPS)".to_string());
        m.insert("Yazıcı kullanmıyorsanız CUPS servisini ve soketlerini kapatır; arka plan yazdırma taraması durur. Yazdırma gerekince tekrar açılabilir.".to_string(), "Disables the CUPS service and sockets if you do not use a printer; background print scanning stops. Can be re-enabled when needed.".to_string());
        m.insert("Yerel ağ keşfi (Avahi/mDNS)".to_string(), "Local network discovery (Avahi/mDNS)".to_string());
        m.insert("Chromecast/AirPlay, ağ yazıcıları ve yerel cihaz keşfini durdurur. Bu özellikleri kullanmıyorsanız oyun için kapatabilirsiniz.".to_string(), "Stops Chromecast/AirPlay, network printers and local device discovery. You can disable it for gaming if you do not use these features.".to_string());
        m.insert("Bluetooth servisi".to_string(), "Bluetooth service".to_string());
        m.insert("Bluetooth oyun kolu veya kulaklık kullanıyorsanız kapatmayın; kapatınca Bluetooth bağlantıları kesilir.".to_string(), "Do not disable if you use a Bluetooth gamepad or headset; disabling cuts Bluetooth connections.".to_string());
        m.insert("Mobil geniş bant (ModemManager)".to_string(), "Mobile broadband (ModemManager)".to_string());
        m.insert("SIM/modem kullanmıyorsanız arka plandaki modem yöneticisini kapatır.".to_string(), "Disables the background modem manager if you do not use a SIM/modem.".to_string());
        m.insert("Paket güncelleme arka planı (PackageKit)".to_string(), "Package update background (PackageKit)".to_string());
        m.insert("Arka plandaki paket taraması/güncelleme bildirimlerini durdurur; elle paket güncellemeyi etkilemez.".to_string(), "Stops background package scanning/update notifications; does not affect manual package updates.".to_string());
        m.insert("Snap arka plan servisi".to_string(), "Snap background service".to_string());
        m.insert("Snap uygulamaları kullanmıyorsanız snapd servisini ve soketini kapatır. Snap uygulamaları kullanıyorsanız açık bırakın.".to_string(), "Disables the snapd service and socket if you do not use Snap applications. Leave enabled if you use Snap applications.".to_string());
        m.insert("Seçilenleri kapat".to_string(), "Disable selected".to_string());
        m.insert("Seçilenleri aç".to_string(), "Enable selected".to_string());
        m.insert("Bu sistemde yok".to_string(), "Not available on this system".to_string());
        m.insert("● Çalışıyor".to_string(), "● Running".to_string());
        m.insert("○ Beklemede (açılışta başlar)".to_string(), "○ Pending (starts at boot)".to_string());
        m.insert("○ Kapalı".to_string(), "○ Off".to_string());
        m.insert("En az bir servis seçin.".to_string(), "Select at least one service.".to_string());
        m.insert("Seçilen servisler için yapılacak değişiklik yok.".to_string(), "Nothing to change for the selected services.".to_string());
        m.insert("Servisleri aç".to_string(), "Enable services".to_string());
        m.insert("Servisleri kapat".to_string(), "Disable services".to_string());
        m.insert("Oyun servislerini aç".to_string(), "Enable gaming services".to_string());
        m.insert("Oyun için gereksiz servisleri kapat".to_string(), "Disable unnecessary services for gaming".to_string());
        m.insert("Seçilen servisler yeniden açılacak ve önyüklemede etkinleştirilecek:\n{services}\n\nÖnce otomatik snapshot alınır.".to_string(), "Selected services will be re-enabled and enabled at boot:\n{services}\n\nAn automatic snapshot will be taken first.".to_string());
        m.insert("Seçilen servisler şimdi kapatılacak ve önyüklemede devre dışı bırakılacak:\n{services}\n\nÖnce otomatik snapshot alınır; 'Son işlemi geri al' ile eski duruma dönebilirsiniz.".to_string(), "Selected services will be stopped now and disabled at boot:\n{services}\n\nAn automatic snapshot will be taken first; you can return to the old state with 'Undo last operation'.".to_string());
        // Görsel yenileme + oyunmodu 0. aşama keşif ekranı
        m.insert("MENÜ".to_string(), "MENU".to_string());
        m.insert("Hazır".to_string(), "Ready".to_string());
        m.insert("İyi durum".to_string(), "Good".to_string());
        m.insert("Dikkat".to_string(), "Attention".to_string());
        m.insert("Kritik".to_string(), "Critical".to_string());
        m.insert("Süreçler".to_string(), "Processes".to_string());
        m.insert("Sistem Analizi".to_string(), "System Analysis".to_string());
        m.insert("0. aşama keşif — salt okunur, hiçbir ayar değiştirilmez.".to_string(), "Stage 0 discovery — read-only, no settings are changed.".to_string());
        m.insert("Keşif raporu yenilendi".to_string(), "Discovery report refreshed".to_string());
        m.insert("Ölç, kanıtla, geri al.".to_string(), "Measure, prove, revert.".to_string());
        m.insert("Sistem & Topoloji".to_string(), "System & Topology".to_string());
        m.insert("Çekirdek & Zamanlayıcı".to_string(), "Kernel & Scheduler".to_string());
        m.insert("Araçlar".to_string(), "Tools".to_string());
        m.insert("GPU & Kesmeler".to_string(), "GPU & Interrupts".to_string());
        m.insert("Ölçüm Planı (CPU vs GPU)".to_string(), "Measurement Plan (CPU vs GPU)".to_string());
        m.insert("Bulgular".to_string(), "Findings".to_string());
        m.insert("Komut satırı: oyunmodu kesif [--json]".to_string(), "Command line: oyunmodu kesif [--json]".to_string());
        m.insert("Mantıksal / fiziksel çekirdek".to_string(), "Logical / physical cores".to_string());
        m.insert("Hibrit P/E".to_string(), "Hybrid P/E".to_string());
        m.insert("Çekirdekler".to_string(), "Cores".to_string());
        m.insert("destekleniyor".to_string(), "supported".to_string());
        m.insert("durum".to_string(), "state".to_string());
        m.insert("çalışan".to_string(), "running".to_string());
        m.insert("kurulu".to_string(), "installed".to_string());
        m.insert("kurulu değil".to_string(), "not installed".to_string());
        m.insert("servis".to_string(), "service".to_string());
        m.insert("çalışıyor".to_string(), "running".to_string());
        m.insert("sürücü".to_string(), "driver".to_string());
        m.insert("Kesme türü".to_string(), "Interrupt type".to_string());
        m.insert("Hat".to_string(), "Lines".to_string());
        m.insert("Kesme".to_string(), "Interrupts".to_string());
        m.insert("Öne çıkan hatlar".to_string(), "Notable lines".to_string());
        m.insert("sched_ext desteklenmiyor".to_string(), "sched_ext not supported".to_string());
        m.insert("açık".to_string(), "on".to_string());
        m.insert("evet".to_string(), "yes".to_string());
        m.insert("var".to_string(), "available".to_string());
        m.insert("yok".to_string(), "none".to_string());
        m.insert("paket".to_string(), "packages".to_string());
        m.insert("çekirdek".to_string(), "kernel".to_string());
        // Oyun Modu panelleri: oyunmodu 1., 2., 4., 5. ve 6. aşamalar
        m.insert("Kıyaslama".to_string(), "Benchmark".to_string());
        m.insert("Gözlem".to_string(), "Monitor".to_string());
        m.insert("Oturumlar".to_string(), "Sessions".to_string());
        m.insert("CPU İzolasyonu".to_string(), "CPU Isolation".to_string());
        m.insert("IRQ Yönlendirme".to_string(), "IRQ Routing".to_string());
        m.insert("örnek".to_string(), "samples".to_string());
        m.insert("Çalışıyor...".to_string(), "Working...".to_string());
        m.insert("temel".to_string(), "baseline".to_string());
        m.insert("aday".to_string(), "candidate".to_string());
        m.insert("etkin".to_string(), "active".to_string());
        m.insert("geri alındı".to_string(), "restored".to_string());
        m.insert("başarısız".to_string(), "failed".to_string());
        m.insert(
            "sahipsiz/çökük (geri alma bekliyor)".to_string(),
            "orphaned/stale (restore pending)".to_string(),
        );
        m.insert(
            "başarısız (geri alındı)".to_string(),
            "failed (rolled back)".to_string(),
        );
        m.insert("bilinmiyor".to_string(), "unknown".to_string());
        m.insert("DOĞRULANDI: kazanç".to_string(), "CONFIRMED: gain".to_string());
        m.insert(
            "DOĞRULANDI: gerileme".to_string(),
            "CONFIRMED: regression".to_string(),
        );
        m.insert(
            "belirsiz / doğrulanamadı".to_string(),
            "ambiguous / not confirmed".to_string(),
        );
        m.insert(
            "ön sonuç — doğrulama gerekli".to_string(),
            "preliminary — verification required".to_string(),
        );
        m.insert("yetersiz veri".to_string(), "insufficient data".to_string());

        // 1. aşama — kıyaslama paneli
        m.insert("Kıyaslama (1. aşama)".to_string(), "Benchmark (stage 1)".to_string());
        m.insert(
            "En az 7 dönüşümlü temel + 7 aday koşusu gerekir. Ön rapor kazanç iddiası değildir; nihai sonuç için aynı meta ile ayrı doğrulama turu şarttır. %0,1 low yalnızca bilgidir.".to_string(),
            "At least 7 alternating baseline + 7 candidate runs are required. A preliminary report is not a gain claim; a separate verification round with the same metadata is required for a final result. 0.1% low is informational only.".to_string(),
        );
        m.insert("Tur listesi yenilendi".to_string(), "Round list refreshed".to_string());
        m.insert(
            "Hiçbir sistem ayarı değiştirilmez; yalnızca log ve meta arşivlenir.".to_string(),
            "No system setting is changed; only logs and metadata are archived.".to_string(),
        );
        m.insert("Turlar".to_string(), "Rounds".to_string());
        m.insert(
            "Kayıtlı tur yok. Aşağıdan yeni bir tur başlatın.".to_string(),
            "No recorded rounds. Start a new round below.".to_string(),
        );
        m.insert(
            "Bu turda henüz koşu yok.".to_string(),
            "No runs in this round yet.".to_string(),
        );
        m.insert("Koşu".to_string(), "Run".to_string());
        m.insert("Faz".to_string(), "Phase".to_string());
        m.insert("Örnek".to_string(), "Samples".to_string());
        m.insert("Uyarılar".to_string(), "Warnings".to_string());
        m.insert(
            "Bu turun koşularını yenile".to_string(),
            "Refresh this round's runs".to_string(),
        );
        m.insert("Koşu listesi yenilendi".to_string(), "Run list refreshed".to_string());
        m.insert("Yeni tur başlat".to_string(), "Start a new round".to_string());
        m.insert(
            "Tur adı (ASCII; ör. cs2-ana)".to_string(),
            "Round name (ASCII; e.g. cs2-main)".to_string(),
        );
        m.insert("Oyun".to_string(), "Game".to_string());
        m.insert("Steam AppID (isteğe bağlı)".to_string(), "Steam AppID (optional)".to_string());
        m.insert("Sahne".to_string(), "Scene".to_string());
        m.insert("Ayarlar açıklaması".to_string(), "Settings description".to_string());
        m.insert("Çözünürlük (isteğe bağlı)".to_string(), "Resolution (optional)".to_string());
        m.insert(
            "Ek sürümler (her satırda anahtar=değer)".to_string(),
            "Extra versions (key=value per line)".to_string(),
        );
        m.insert(
            "Log aralığı (ms; 0 = kare modu)".to_string(),
            "Log interval (ms; 0 = frame mode)".to_string(),
        );
        m.insert(
            "Log süresi (s, isteğe bağlı)".to_string(),
            "Log duration (s, optional)".to_string(),
        );
        m.insert("Isınma kesimi (s)".to_string(), "Warmup cut (s)".to_string());
        m.insert("Anlamlılık eşiği (%)".to_string(), "Significance threshold (%)".to_string());
        m.insert("Not (isteğe bağlı)".to_string(), "Note (optional)".to_string());
        m.insert("Tur başlat".to_string(), "Start round".to_string());
        m.insert(
            "Sürümler, çekirdek/OS/MangoHud sürümleriyle birlikte otomatik kaydedilir.".to_string(),
            "Versions are saved automatically together with kernel/OS/MangoHud versions.".to_string(),
        );
        m.insert("Koşu ekle".to_string(), "Add run".to_string());
        m.insert("Seçili tur".to_string(), "Selected round".to_string());
        m.insert("Faz:".to_string(), "Phase:".to_string());
        m.insert("Temel (baseline)".to_string(), "Baseline".to_string());
        m.insert("Aday (candidate)".to_string(), "Candidate".to_string());
        m.insert("MangoHud CSV yolu:".to_string(), "MangoHud CSV path:".to_string());
        m.insert("Rapor ve doğrulama".to_string(), "Report and verification".to_string());
        m.insert("Birincil tur:".to_string(), "Primary round:".to_string());
        m.insert("seçilmedi".to_string(), "not selected".to_string());
        m.insert("Doğrulama turu:".to_string(), "Verification round:".to_string());
        m.insert("Doğrulama yok".to_string(), "No verification".to_string());
        m.insert("Rapor oluştur".to_string(), "Build report".to_string());
        m.insert(
            "Doğrulama turu aynı meta ile başlatılmış ve baseline'ı yeniden ölçülmüş olmalıdır.".to_string(),
            "The verification round must be started with the same metadata and re-measure the baseline.".to_string(),
        );
        m.insert("Nihai sonuç".to_string(), "Final decision".to_string());
        m.insert("Gerekçeler:".to_string(), "Reasons:".to_string());
        m.insert("JSON görünümü".to_string(), "JSON view".to_string());
        m.insert(
            "Rapor henüz oluşturulmadı.".to_string(),
            "Report has not been built yet.".to_string(),
        );
        m.insert("Tek log analizi".to_string(), "Single log analysis".to_string());
        m.insert("Isınma (s):".to_string(), "Warmup (s):".to_string());
        m.insert("Log aralığı (ms):".to_string(), "Log interval (ms):".to_string());
        m.insert("Analiz et".to_string(), "Analyze".to_string());
        m.insert("Tur değişti; raporu yeniden oluşturun.".to_string(), "The round changed; rebuild the report.".to_string());
        m.insert("Rapor hazır".to_string(), "Report ready".to_string());
        m.insert("Analiz tamam".to_string(), "Analysis complete".to_string());
        m.insert("Önce bir tur seçin veya başlatın.".to_string(), "Select or start a round first.".to_string());
        m.insert("MangoHud CSV yolu gerekli.".to_string(), "MangoHud CSV path is required.".to_string());
        m.insert("Önce bir tur seçin.".to_string(), "Select a round first.".to_string());
        m.insert("Tur başlatılıyor...".to_string(), "Starting round...".to_string());
        m.insert("Koşu ekleniyor...".to_string(), "Adding run...".to_string());
        m.insert("Rapor hesaplanıyor...".to_string(), "Computing report...".to_string());
        m.insert("Log analiz ediliyor...".to_string(), "Analyzing log...".to_string());

        // 2. aşama — oturumlar paneli
        m.insert("Oturumlar (2. aşama)".to_string(), "Sessions (stage 2)".to_string());
        m.insert(
            "Geçici değişikliklerin eski değerleri burada saklanır. Sahipsiz (stale) oturumlar çökmüş bir süreçten kalmış olabilir; geri alma root yetkisiyle eski değerleri yazar.".to_string(),
            "Old values of temporary changes are stored here. Orphaned (stale) sessions may be left by a crashed process; rollback writes the old values with root privileges.".to_string(),
        );
        m.insert("Oturum listesi yenilendi".to_string(), "Session list refreshed".to_string());
        m.insert("Kayıtlı oturum yok.".to_string(), "No recorded sessions.".to_string());
        m.insert("Oturum ayrıntıları".to_string(), "Session details".to_string());
        m.insert("Oturum seçin.".to_string(), "Select a session.".to_string());
        m.insert("Önce bir oturum seçin.".to_string(), "Select a session first.".to_string());
        m.insert("Oluşturma".to_string(), "Created".to_string());
        m.insert("Güncelleme".to_string(), "Updated".to_string());
        m.insert("Kapanış".to_string(), "Closed".to_string());
        m.insert("Değişiklikler".to_string(), "Changes".to_string());
        m.insert("Geri yazılacak eski değerler".to_string(), "Old values to restore".to_string());
        m.insert(
            "Geri alma işlemleri (JSON, root yardımcısına gidecek):".to_string(),
            "Restore operations (JSON, sent to root helper):".to_string(),
        );
        m.insert("Notlar".to_string(), "Notes".to_string());
        m.insert(
            "Bu işlem root yetkisiyle eski değerleri (ör. /proc/irq/<N>/smp_affinity_list) geri yazar; kalıcı ayar bırakmaz.".to_string(),
            "This operation restores old values (e.g. /proc/irq/<N>/smp_affinity_list) with root privileges; it leaves no permanent setting.".to_string(),
        );
        m.insert(
            "Oturum sahibi süreç hâlâ çalışıyor; geri alma bu sürecin kullandığı geçici değişiklikleri şimdi geri yazar.".to_string(),
            "The session owner process is still running; rollback restores the temporary changes used by this process now.".to_string(),
        );
        m.insert(
            "Geri alma planını okudum; root işlemini onaylıyorum.".to_string(),
            "I have read the restore plan; I approve the root operation.".to_string(),
        );
        m.insert("Seçili oturumu geri al (root)".to_string(), "Restore selected session (root)".to_string());
        m.insert("Bu oturum zaten geri alınmış.".to_string(), "This session has already been restored.".to_string());
        m.insert(
            "Bu oturum başarısız kapatılmış; geri alınacak değişiklik yok.".to_string(),
            "This session was closed as failed; there is nothing to restore.".to_string(),
        );

        // 4. aşama — gözlem paneli
        m.insert("Gözlem (4. aşama)".to_string(), "Monitor (stage 4)".to_string());
        m.insert(
            "CPU, PSI, bellek, IRQ, frekans ve sıcaklık örnekleri salt okunur toplanır; hiçbir ayar değiştirilmez, root gerekmez.".to_string(),
            "CPU, PSI, memory, IRQ, frequency and temperature samples are collected read-only; no setting is changed and root is not required.".to_string(),
        );
        m.insert("Örnekleme aralığı (ms):".to_string(), "Sampling interval (ms):".to_string());
        m.insert("Süre (s):".to_string(), "Duration (s):".to_string());
        m.insert("Etiket (isteğe bağlı):".to_string(), "Label (optional):".to_string());
        m.insert("Raporu arşivle".to_string(), "Archive report".to_string());
        m.insert("Başlat".to_string(), "Start".to_string());
        m.insert("Durduruluyor".to_string(), "Stopping".to_string());
        m.insert(
            "Sarmalanan komutla gözlem için CLI: oyunmodu olc -- <komut>".to_string(),
            "For observation with a wrapped command use CLI: oyunmodu olc -- <command>".to_string(),
        );
        m.insert("Gözlem raporu yok.".to_string(), "No observation report.".to_string());
        m.insert("Örnekleme aralığı sayı değil:".to_string(), "Sampling interval is not a number:".to_string());
        m.insert("Gözlem süresi sayı değil:".to_string(), "Observation duration is not a number:".to_string());
        m.insert("Gözlem başladı".to_string(), "Observation started".to_string());
        m.insert("Arşiv".to_string(), "Archive".to_string());
        m.insert("Gözlem durduruldu".to_string(), "Observation stopped".to_string());
        m.insert("Gözlem tamamlandı".to_string(), "Observation completed".to_string());
        m.insert("Arşiv kaydedilemedi".to_string(), "Archive could not be saved".to_string());

        // 5. aşama — CPU izolasyonu paneli
        m.insert("CPU İzolasyonu (5. aşama)".to_string(), "CPU Isolation (stage 5)".to_string());
        m.insert(
            "Oyun ayrılmış CPU'larda geçici bir systemd kapsamında çalışır. Root kullanılmaz, kalıcı ayar yazılmaz, gerçek zamanlı (RT) öncelik verilmez.".to_string(),
            "The game runs in a temporary systemd scope on dedicated CPUs. Root is not used, no permanent setting is written, and no real-time (RT) priority is applied.".to_string(),
        );
        m.insert("Oyun CPU listesi (boş = otomatik):".to_string(), "Game CPU list (empty = automatic):".to_string());
        m.insert(
            "Komut satırı (tırnaklı argümanlar; kabuk yok):".to_string(),
            "Command line (quoted arguments; no shell):".to_string(),
        );
        m.insert("Plan oluştur".to_string(), "Build plan".to_string());
        m.insert("İzole çalıştır".to_string(), "Run isolated".to_string());
        m.insert("Komut çalışıyor...".to_string(), "Command is running...".to_string());
        m.insert(
            "Komut normal kullanıcı olarak çalışır; systemd-run kapsamı komut bitince kalkar. Çıktıyı terminalde görmek için CLI kullanın.".to_string(),
            "The command runs as a normal user; the systemd-run scope disappears when it exits. Use the CLI to see output in a terminal.".to_string(),
        );
        m.insert("Çalıştırılacak komut gerekli.".to_string(), "A command to run is required.".to_string());
        m.insert("Plan hazır".to_string(), "Plan ready".to_string());
        m.insert("oyun CPU'ları".to_string(), "game CPUs".to_string());
        m.insert(
            "İzolasyon planı bu sistemde uygulanamaz.".to_string(),
            "The isolation plan cannot be applied on this system.".to_string(),
        );
        m.insert("Önce plan oluşturun.".to_string(), "Build a plan first.".to_string());
        m.insert("İzole komut çalışıyor".to_string(), "Isolated command is running".to_string());
        m.insert(
            "İzole komut tamamlandı, çıkış kodu".to_string(),
            "Isolated command finished, exit code".to_string(),
        );

        // 6. aşama — IRQ yönlendirme paneli
        m.insert("IRQ Yönlendirme (6. aşama)".to_string(), "IRQ Routing (stage 6)".to_string());
        m.insert(
            "Plan salt okunurdur. Uygulama yalnızca açık onayla ve root yardımcısı üzerinden /proc/irq/<N>/smp_affinity_list dosyalarına yazılır; kalıcı ayar yapılmaz.".to_string(),
            "The plan is read-only. Application writes to /proc/irq/<N>/smp_affinity_list files only with explicit confirmation and via the root helper; no permanent setting is made.".to_string(),
        );
        m.insert("Hedef CPU listesi (ör. 8-11):".to_string(), "Target CPU list (e.g. 8-11):".to_string());
        m.insert("Seçim:".to_string(), "Selection:".to_string());
        m.insert("GPU IRQ hatları".to_string(), "GPU IRQ lines".to_string());
        m.insert("Belirli IRQ numaraları".to_string(), "Specific IRQ numbers".to_string());
        m.insert(
            "IRQ numaraları (virgül/boşlukla):".to_string(),
            "IRQ numbers (comma/space separated):".to_string(),
        );
        m.insert(
            "Paylaşımlı hatları da dahil et (diğer aygıtları etkileyebilir)".to_string(),
            "Include shared lines (may affect other devices)".to_string(),
        );
        m.insert("Uygulama (root)".to_string(), "Apply (root)".to_string());
        m.insert(
            "Dikkat: Uygulama root yetkisiyle /proc/irq/<N>/smp_affinity_list dosyalarını geçici olarak değiştirir. Eski CPU listeleri oturum kaydına yazılır; kalıcı ayar yapılmaz. GUI'de sarmalanan komut olmadığından değişiklikler siz geri alana kadar etkin kalır. Geri alma: Oturumlar sekmesi veya `oyunmodu geri-al --oturum <ID> --uygula`.".to_string(),
            "Warning: Applying temporarily changes /proc/irq/<N>/smp_affinity_list files with root privileges. Old CPU lists are saved to a session record; no permanent setting is made. Because no command is wrapped in the GUI, changes remain active until you restore them. Rollback: Sessions tab or `oyunmodu geri-al --oturum <ID> --uygula`.".to_string(),
        );
        m.insert("Hedef CPU'lar".to_string(), "Target CPUs".to_string());
        m.insert("Seçili hat".to_string(), "Selected lines".to_string());
        m.insert(
            "Planı ve geri alma adımını okudum; root işlemini onaylıyorum.".to_string(),
            "I have read the plan and rollback step; I approve the root operation.".to_string(),
        );
        m.insert(
            "IRQ değişikliklerini uygula (root)".to_string(),
            "Apply IRQ changes (root)".to_string(),
        );
        m.insert(
            "Seçili IRQ hattı yok; uygulanacak değişiklik bulunmuyor.".to_string(),
            "No IRQ line is selected; there is no change to apply.".to_string(),
        );
        m.insert("hat seçildi".to_string(), "lines selected".to_string());
        m.insert("hat uygulandı".to_string(), "lines applied".to_string());
        m.insert("oturum".to_string(), "session".to_string());
        m.insert("Geri alma".to_string(), "Rollback".to_string());

        // Ana pencere durum/etiket çevirileri
        m.insert(
            "Bir oyun seçin.".to_string(),
            "Select a game.".to_string(),
        );
        m.insert(
            "En çok bellek kullanan süreçler".to_string(),
            "Top memory-using processes".to_string(),
        );
        m.insert(
            "Geri yüklenecek kategoriler:".to_string(),
            "Categories to restore:".to_string(),
        );
        m.insert(
            "Güncellemeler".to_string(),
            "Updates".to_string(),
        );
        m.insert(
            "PCI GPU bulunamadı.".to_string(),
            "No PCI GPU found.".to_string(),
        );
        m.insert(
            "SMT: açık".to_string(),
            "SMT: on".to_string(),
        );
        m.insert(
            "SMT: kapalı".to_string(),
            "SMT: off".to_string(),
        );
        m.insert(
            "Snapshot yok.".to_string(),
            "No snapshot.".to_string(),
        );
        m.insert(
            "Tarama tamamlandı".to_string(),
            "Scan completed".to_string(),
        );
        m.insert(
            "destekli".to_string(),
            "supported".to_string(),
        );
        m.insert(
            "irqbalance: yok".to_string(),
            "irqbalance: none".to_string(),
        );
        m.insert(
            "sched_ext: yok".to_string(),
            "sched_ext: none".to_string(),
        );
        // Dosya seçici ve arka plan/komut sarmalama güncellemeleri
        m.insert(
            "Arka plan işlemi durduruluyor; geri alma tamamlanınca pencereyi kapatabilirsiniz.".to_string(),
            "Background operation is stopping; you can close the window once rollback completes.".to_string(),
        );
        m.insert(
            "Arka plan işlemi sürüyor; tamamlanmasını bekleyin.".to_string(),
            "A background operation is in progress; wait for it to finish.".to_string(),
        );
        m.insert(
            "Bir dosyaya tıklayın.".to_string(),
            "Click a file.".to_string(),
        );
        m.insert(
            "Bu dizinde öğe yok.".to_string(),
            "No items in this directory.".to_string(),
        );
        m.insert(
            "Bu dosya zaten var; üzerine yazmak için onaylayın.".to_string(),
            "This file already exists; confirm to overwrite.".to_string(),
        );
        m.insert(
            "Dizin bulunamadı:".to_string(),
            "Directory not found:".to_string(),
        );
        m.insert(
            "Dizin okunamadı".to_string(),
            "Directory could not be read".to_string(),
        );
        m.insert(
            "Dizin okunamadı:".to_string(),
            "Directory could not be read:".to_string(),
        );
        m.insert(
            "Dosya adı:".to_string(),
            "File name:".to_string(),
        );
        m.insert(
            "Ev".to_string(),
            "Home".to_string(),
        );
        m.insert(
            "Geçersiz dosya adı (yol ayırıcı içeremez).".to_string(),
            "Invalid file name (cannot contain path separators).".to_string(),
        );
        m.insert(
            "Git".to_string(),
            "Go".to_string(),
        );
        m.insert(
            "Kaydet".to_string(),
            "Save".to_string(),
        );
        m.insert(
            "Liste çok uzun; yalnızca ilk 500 dizin/dosya gösteriliyor.".to_string(),
            "The list is too long; only the first 500 directories/files are shown.".to_string(),
        );
        m.insert(
            "Raporu dışa aktar".to_string(),
            "Export report".to_string(),
        );
        m.insert(
            "MangoHud CSV dosyası seç".to_string(),
            "Select MangoHud CSV file".to_string(),
        );
        m.insert(
            "Gizli dosyaları göster".to_string(),
            "Show hidden files".to_string(),
        );
        m.insert(
            "Tüm dosyaları göster (CSV dışı dahil)".to_string(),
            "Show all files (including non-CSV)".to_string(),
        );
        m.insert(
            "Üst dizin".to_string(),
            "Parent directory".to_string(),
        );
        m.insert(
            "Üzerine yaz".to_string(),
            "Overwrite".to_string(),
        );
        m.insert(
            "Dikkat: Uygulama root yetkisiyle /proc/irq/<N>/smp_affinity_list dosyalarını geçici olarak değiştirir. Eski CPU listeleri oturum kaydına yazılır; kalıcı ayar yapılmaz. Komut sarmalanmadığı için değişiklikler siz geri alana kadar etkin kalır. Geri alma: Oturumlar sekmesi veya `oyunmodu geri-al --oturum <ID> --uygula`.".to_string(),
            "Warning: Applying temporarily changes /proc/irq/<N>/smp_affinity_list files with root privileges. Old CPU lists are saved to a session record; no permanent setting is made. Because no command is wrapped, changes remain active until you restore them. Rollback: Sessions tab or `oyunmodu geri-al --oturum <ID> --uygula`.".to_string(),
        );
        m.insert(
            "Dikkat: Uygulama root yetkisiyle /proc/irq/<N>/smp_affinity_list dosyalarını geçici olarak değiştirir. Eski CPU listeleri oturum kaydına yazılır; kalıcı ayar yapılmaz. Komut çalışırken değişiklikler etkindir; çıkışta otomatik geri alınır. Root onayı için pkexec istenebilir.".to_string(),
            "Warning: Applying temporarily changes /proc/irq/<N>/smp_affinity_list files with root privileges. Old CPU lists are saved to a session record; no permanent setting is made. Changes remain active while the command runs and are automatically rolled back on exit. pkexec may be requested for root authorization.".to_string(),
        );
        m.insert(
            "Durdur ve geri al".to_string(),
            "Stop and roll back".to_string(),
        );
        m.insert(
            "Geri alma sürüyor (root onayı istenebilir)".to_string(),
            "Rollback in progress (root authorization may be requested)".to_string(),
        );
        m.insert(
            "Geri alma sürüyor (root onayı istenebilir)...".to_string(),
            "Rollback in progress (root authorization may be requested)...".to_string(),
        );
        m.insert(
            "Geri alma sürüyor...".to_string(),
            "Rollback in progress...".to_string(),
        );
        m.insert(
            "Gözlemlenecek komut (boş = süreli):".to_string(),
            "Command to monitor (empty = timed):".to_string(),
        );
        m.insert(
            "IRQ değişiklikleri uygulanıyor (root onayı istenebilir)".to_string(),
            "Applying IRQ changes (root authorization may be requested)".to_string(),
        );
        m.insert(
            "IRQ değişiklikleri uygulanıyor (root onayı istenebilir)...".to_string(),
            "Applying IRQ changes (root authorization may be requested)...".to_string(),
        );
        m.insert(
            "IRQ işlemi sürüyor...".to_string(),
            "IRQ operation in progress...".to_string(),
        );
        m.insert(
            "Komut başlatılamadı".to_string(),
            "Command could not be started".to_string(),
        );
        m.insert(
            "Komut durduruldu".to_string(),
            "Command stopped".to_string(),
        );
        m.insert(
            "Komut gözleniyor".to_string(),
            "Monitoring command".to_string(),
        );
        m.insert(
            "Komut normal kullanıcı olarak çalışır; systemd-run kapsamı komut bitince kalkar. Çıktı aşağıda canlı gösterilir; Durdur komut grubunu sonlandırır.".to_string(),
            "The command runs as a normal user; the systemd-run scope disappears when it exits. Output is shown live below; Stop terminates the command group.".to_string(),
        );
        m.insert(
            "Komut tamamlandı".to_string(),
            "Command completed".to_string(),
        );
        m.insert(
            "Komut verilirse IRQ değişiklikleri komut boyunca geçerli olur; komut normal çıkışta, hata durumunda veya Durdur ile otomatik geri alınır. Komut çıktısı aşağıda canlı gösterilir.".to_string(),
            "If a command is given, IRQ changes remain active for the duration of the command and are automatically rolled back on normal exit, on error, or when stopped. Command output is shown live below.".to_string(),
        );
        m.insert(
            "Komut yazılırsa süre alanı yok sayılır; gözlem komut bitince sonlanır. Komut çıktısı canlı gösterilir ve Durdur komutu sonlandırır.".to_string(),
            "If a command is entered, the duration field is ignored and monitoring ends when the command exits. Command output is shown live and Stop terminates the command.".to_string(),
        );
        m.insert(
            "Komut çalışıyor; çıkışta otomatik geri alınacak...".to_string(),
            "Command is running; it will be rolled back automatically on exit...".to_string(),
        );
        m.insert(
            "Komut çıktısı".to_string(),
            "Command output".to_string(),
        );
        m.insert(
            "Komut çıktısı bekleniyor...".to_string(),
            "Waiting for command output...".to_string(),
        );
        m.insert(
            "Raporu dışa aktar...".to_string(),
            "Export report...".to_string(),
        );
        m.insert(
            "Sarmalanacak komut (isteğe bağlı; boş = elle geri al):".to_string(),
            "Command to wrap (optional; empty = manual rollback):".to_string(),
        );
        m.insert(
            "geri alınamadı".to_string(),
            "could not be restored".to_string(),
        );
        m.insert(
            "komut bitince durur".to_string(),
            "stops when the command exits".to_string(),
        );
        m.insert(
            "komut sonlandırılıp değişiklikler geri alınacak".to_string(),
            "the command will be terminated and changes rolled back".to_string(),
        );
        m.insert(
            "komut çalışıyor".to_string(),
            "command is running".to_string(),
        );
        m.insert(
            "komut çıkış kodu".to_string(),
            "command exit code".to_string(),
        );
        m.insert(
            "çıkış kodu".to_string(),
            "exit code".to_string(),
        );
        m.insert(
            "İzolasyon komutu boş.".to_string(),
            "Isolation command is empty.".to_string(),
        );
        m.insert(
            "İzole komut durduruldu".to_string(),
            "Isolated command stopped".to_string(),
        );
        m.insert("Abrek sysctl ayarlarını geri al".to_string(), "Restore Abrek sysctl settings".to_string());
        m.insert("Arka plan işi başlatılamadı: {e}".to_string(), "Could not start background job: {e}".to_string());
        m.insert("Arka plan işi beklenmedik şekilde sona erdi".to_string(), "Background job ended unexpectedly".to_string());
        m.insert("Arka plan işlemi sürüyor; kapatmadan önce tamamlanmasını bekleyin.".to_string(), "A background job is running; wait for it to finish before closing.".to_string());
        m.insert("Ağ: ↓ {down}/s  ↑ {up}/s | Disk I/O: R {read}/s  W {write}/s".to_string(), "Network: ↓ {down}/s  ↑ {up}/s | Disk I/O: R {read}/s  W {write}/s".to_string());
        m.insert("BBR + fq etkinleştir".to_string(), "Enable BBR + fq".to_string());
        m.insert("Bazı servisler güncellenemedi".to_string(), "Some services could not be updated".to_string());
        m.insert("Bağlantıyı kopyala".to_string(), "Copy link".to_string());
        m.insert("Bağımlılıklar sorgulanıyor...".to_string(), "Querying dependencies...".to_string());
        m.insert("Başka bir arka plan işlemi sürüyor.".to_string(), "Another background job is running.".to_string());
        m.insert("Başlatma Seçeneği Oluşturucu".to_string(), "Launch Option Builder".to_string());
        m.insert("Bilinen Sorunlar".to_string(), "Known Issues".to_string());
        m.insert("Bir dosyaya tıklayın veya yukarıya ad/yol yazın.".to_string(), "Click a file or type a name/path above.".to_string());
        m.insert("Boyut: {size}".to_string(), "Size: {size}".to_string());
        m.insert("Bu dosya CSV değil (tüm dosyaları göstermek için kutuyu işaretleyin).".to_string(), "This file is not a CSV (check the box to show all files).".to_string());
        m.insert("DEĞİŞKEN".to_string(), "VARIABLE".to_string());
        m.insert("Doctor tamamlandı".to_string(), "Doctor completed".to_string());
        m.insert("Dosya adı veya yolu:".to_string(), "File name or path:".to_string());
        m.insert("Dosya bulunamadı".to_string(), "File not found".to_string());
        m.insert("Dosya kaydedilemedi".to_string(), "Could not save file".to_string());
        m.insert("Dosya yazılamadı".to_string(), "Could not write file".to_string());
        m.insert("Doğrula".to_string(), "Validate".to_string());
        m.insert("Ekle".to_string(), "Add".to_string());
        m.insert("Eksik tweak'leri uygula".to_string(), "Apply missing tweaks".to_string());
        m.insert("Etiketler: {tags}".to_string(), "Tags: {tags}".to_string());
        m.insert("FPS Logları (MangoHud)".to_string(), "FPS Logs (MangoHud)".to_string());
        m.insert("Fark".to_string(), "Diff".to_string());
        m.insert("Fark yok (sistem snapshot ile aynı).".to_string(), "No differences (system matches the snapshot).".to_string());
        m.insert("Farkı gör".to_string(), "View diff".to_string());
        m.insert("Geri alma başarısız".to_string(), "Rollback failed".to_string());
        m.insert("Geri alma tamamlanamadı".to_string(), "Rollback could not be completed".to_string());
        m.insert("Geri alınacak işlem yok.".to_string(), "No operation to roll back.".to_string());
        m.insert("Geri alındı".to_string(), "Rolled back".to_string());
        m.insert("Geri alınıyor...".to_string(), "Rolling back...".to_string());
        m.insert("Geri yükleme hatası".to_string(), "Restore error".to_string());
        m.insert("Geri yükleniyor...".to_string(), "Restoring...".to_string());
        m.insert("Geçersiz hedef dosya adı.".to_string(), "Invalid target file name.".to_string());
        m.insert("Güç profili uygulanıyor...".to_string(), "Applying power profile...".to_string());
        m.insert("Güç profili: performance".to_string(), "Power profile: performance".to_string());
        m.insert("Hazır seçenekler:".to_string(), "Presets:".to_string());
        m.insert("Hedef bir dizin; dosya adı seçin.".to_string(), "Target is a directory; choose a file name.".to_string());
        m.insert("Hedef dizin bulunamadı.".to_string(), "Target directory not found.".to_string());
        m.insert("Hedef dosya zaten var; üzerine yazmak için onaylayın.".to_string(), "Target file already exists; confirm to overwrite.".to_string());
        m.insert("Henüz trend örneği yok.".to_string(), "No trend samples yet.".to_string());
        m.insert("KWin AllowTearing Aç".to_string(), "Enable KWin AllowTearing".to_string());
        m.insert("Kaldırılacak yetim paket yok.".to_string(), "No orphan packages to remove.".to_string());
        m.insert("Kaydı temizle".to_string(), "Clear history".to_string());
        m.insert("MangoHud CSV logu bulunamadı (MANGOHUD_LOG_DIR veya ~/MangoHud).".to_string(), "No MangoHud CSV logs found (MANGOHUD_LOG_DIR or ~/MangoHud).".to_string());
        m.insert("Ortam dosyası: {path}".to_string(), "Environment file: {path}".to_string());
        m.insert("Ortam:".to_string(), "Environment:".to_string());
        m.insert("Otomatik Snapshot".to_string(), "Automatic Snapshot".to_string());
        m.insert("Otomatik güncelleme denetimini etkinleştir (günde en fazla 1 kez, GitHub API)".to_string(), "Enable automatic update check (at most once a day, GitHub API)".to_string());
        m.insert("Oturum açılışında Abrek Optimizer'ı başlat".to_string(), "Start Abrek Optimizer on login".to_string());
        m.insert("Oyun tweak'leri uygulanıyor...".to_string(), "Applying game tweaks...".to_string());
        m.insert("Paket önbelleği temizleniyor...".to_string(), "Cleaning package cache...".to_string());
        m.insert("Paketler kaldırılıyor...".to_string(), "Removing packages...".to_string());
        m.insert("PipeWire RT önceliği".to_string(), "PipeWire RT priority".to_string());
        m.insert("Profil kaydedildi".to_string(), "Profile saved".to_string());
        m.insert("Profil uygulanamadı".to_string(), "Profile could not be applied".to_string());
        m.insert("Profil uygulandı".to_string(), "Profile applied".to_string());
        m.insert("Profil uygulanıyor...".to_string(), "Applying profile...".to_string());
        m.insert("Proton Notları".to_string(), "Proton Notes".to_string());
        m.insert("Rust/egui port — orijinal Python/PySide6 projesinden taşınmıştır.".to_string(), "Rust/egui port — ported from the original Python/PySide6 project.".to_string());
        m.insert("Sağlık Trendi".to_string(), "Health Trend".to_string());
        m.insert("Servisler açılıyor...".to_string(), "Starting services...".to_string());
        m.insert("Servisler güncellendi".to_string(), "Services updated".to_string());
        m.insert("Servisler kapatılıyor...".to_string(), "Stopping services...".to_string());
        m.insert("Seç".to_string(), "Select".to_string());
        m.insert("Seçili servis yok.".to_string(), "No service selected.".to_string());
        m.insert("Seçimi temizle".to_string(), "Clear selection".to_string());
        m.insert("Shader cache ortamı kurulu ✓".to_string(), "Shader cache environment is configured ✓".to_string());
        m.insert("Shader cache ortamını uygula".to_string(), "Apply shader cache environment".to_string());
        m.insert("Shader cache temizle".to_string(), "Clear shader cache".to_string());
        m.insert("Sistem durumu henüz okunmadı.".to_string(), "System status has not been read yet.".to_string());
        m.insert("Snapshot alınamadı: {e}".to_string(), "Could not take snapshot: {e}".to_string());
        m.insert("Snapshot geri yüklendi".to_string(), "Snapshot restored".to_string());
        m.insert("Snapshot silindi: {name}".to_string(), "Snapshot deleted: {name}".to_string());
        m.insert("Snapshot Özeti".to_string(), "Snapshot Summary".to_string());
        m.insert("Son işlem geri alındı".to_string(), "Last operation rolled back".to_string());
        m.insert("Son işlem: {desc} ({time})".to_string(), "Last operation: {desc} ({time})".to_string());
        m.insert("Son işlemin snapshot'ı bulunamadı.".to_string(), "Snapshot for the last operation was not found.".to_string());
        m.insert("Son skor: {score} • {n} örnek (saatlik kayıt)".to_string(), "Last score: {score} • {n} samples (hourly records)".to_string());
        m.insert("Steam'de Aç".to_string(), "Open in Steam".to_string());
        m.insert("Temizlik yapılıyor...".to_string(), "Cleaning...".to_string());
        m.insert("Tweak hatası".to_string(), "Tweak error".to_string());
        m.insert("Tweak uygulanamadı, geri alındı".to_string(), "Tweak could not be applied, rolled back".to_string());
        m.insert("Tümünü Geri Yükle".to_string(), "Restore All".to_string());
        m.insert("VRAM".to_string(), "VRAM".to_string());
        m.insert("Yeni sürüm: {version} ({tag})".to_string(), "New version: {version} ({tag})".to_string());
        m.insert("Yeniden hesapla".to_string(), "Recalculate".to_string());
        m.insert("Yetim paketler kaldırılıyor...".to_string(), "Removing orphan packages...".to_string());
        m.insert("Yetim paketler temizlendi".to_string(), "Orphan packages cleaned".to_string());
        m.insert("Yük".to_string(), "Load".to_string());
        m.insert("adım".to_string(), "step".to_string());
        m.insert("ayrıcalıklı yardımcı başarısız (çıkış kodu {code})".to_string(), "privileged helper failed (exit code {code})".to_string());
        m.insert("değer".to_string(), "value".to_string());
        m.insert("dosya.csv veya /tam/yol.csv".to_string(), "file.csv or /full/path.csv".to_string());
        m.insert("güncelleme iş parçacığı kapandı".to_string(), "update thread closed".to_string());
        m.insert("işlem #{n} başarısız: {message}".to_string(), "operation #{n} failed: {message}".to_string());
        m.insert("işlem başarısız".to_string(), "operation failed".to_string());
        m.insert("komut yok".to_string(), "no command".to_string());
        m.insert("paket kaldırıldı".to_string(), "package removed".to_string());
        m.insert("root op yok".to_string(), "no root op".to_string());
        m.insert("tweak'ler uygulandı".to_string(), "tweaks applied".to_string());
        m.insert("uygulanacak tweak yok.".to_string(), "no tweaks to apply.".to_string());
        m.insert("{crit} kritik, {warn} uyarı, {info} bilgi".to_string(), "{crit} critical, {warn} warning, {info} info".to_string());
        m.insert("{label} kopyala".to_string(), "Copy {label}".to_string());
        m.insert("{manager}: {count} paket".to_string(), "{manager}: {count} packages".to_string());
        m.insert("{n} MangoHud logu bulundu.".to_string(), "{n} MangoHud logs found.".to_string());
        m.insert("{n} komut/adım".to_string(), "{n} commands/steps".to_string());
        m.insert("{ok} tamam • {need} uygulanmalı • {manual} manuel".to_string(), "{ok} done • {need} to apply • {manual} manual".to_string());
        m.insert("Önbellek temizlendi".to_string(), "Cache cleaned".to_string());
        m.insert("Önce / Sonra Farkı".to_string(), "Before / After Diff".to_string());
        m.insert("Önce ve sonra logu seçin.".to_string(), "Select before and after logs.".to_string());
        m.insert("Öneri".to_string(), "Suggestion".to_string());
        m.insert("Öneriler uygulanıyor...".to_string(), "Applying recommendations...".to_string());
        m.insert("Sistem ayarı uygulanıyor...".to_string(), "Applying system setting...".to_string());
        m.insert("Sistem ayarı".to_string(), "System setting".to_string());
        m.insert("Bu öneriyi uygula".to_string(), "Apply this recommendation".to_string());
        m.insert("Özel seçenekleri doğrula:".to_string(), "Validate custom options:".to_string());
        m.insert("çıkış kodu {code}".to_string(), "exit code {code}".to_string());
        m.insert("İncele".to_string(), "Inspect".to_string());
        m.insert("İsim:".to_string(), "Name:".to_string());
        m.insert("İşlem uygulanıyor...".to_string(), "Applying operation...".to_string());
        m.insert("↶ Son işlemi geri al".to_string(), "↶ Roll back last operation".to_string());
        m.insert("○ Steam'de kurulu değil".to_string(), "○ Not installed in Steam".to_string());
        m.insert("● Steam'de kurulu".to_string(), "● Installed in Steam".to_string());
        m.insert("✓ Geçerli başlatma seçeneği.".to_string(), "✓ Valid launch option.".to_string());
        m.insert("✓ Otomatik başlatma etkin".to_string(), "✓ Autostart enabled".to_string());
        m.insert("✓ Otomatik başlatma kapatıldı".to_string(), "✓ Autostart disabled".to_string());
        m.insert("✓ Otomatik snapshot: {name}".to_string(), "✓ Automatic snapshot: {name}".to_string());
        m.insert("✓ {size} boşaltıldı".to_string(), "✓ {size} freed".to_string());
        m.insert("✗ Steam açılamadı: {e}".to_string(), "✗ Could not open Steam: {e}".to_string());
        m.insert("zram kur".to_string(), "Install zram".to_string());
        m.insert("NVIDIA maksimum performans".to_string(), "NVIDIA maximum performance".to_string());
        m.insert("KWin AllowTearing Kapat".to_string(), "Disable KWin AllowTearing".to_string());
        m.insert("KWin LatencyPolicy: ExtremelyLow".to_string(), "KWin LatencyPolicy: ExtremelyLow".to_string());
        m.insert("scx_bpfland Gaming".to_string(), "scx_bpfland Gaming".to_string());
        m.insert("MangoHud kur".to_string(), "Install MangoHud".to_string());
        m.insert("GameMode kur".to_string(), "Install GameMode".to_string());
        m.insert("Gamescope kur".to_string(), "Install Gamescope".to_string());
        m.insert("AMD GPU: high".to_string(), "AMD GPU: high".to_string());
        m.insert("AMD GPU: auto".to_string(), "AMD GPU: auto".to_string());
        m.insert("Önce olarak yükle".to_string(), "Load as before".to_string());
        m.insert("Sonra olarak yükle".to_string(), "Load as after".to_string());
        m.insert("Veri yok.".to_string(), "No data.".to_string());
        m.insert("Önce: {source}".to_string(), "Before: {source}".to_string());
        m.insert("Sonra: {source}".to_string(), "After: {source}".to_string());
        m.insert("GPU yükü: {pct}%".to_string(), "GPU load: {pct}%".to_string());
        m.insert("CPU yükü: {pct}%".to_string(), "CPU load: {pct}%".to_string());
        m.insert("Profil: {name}".to_string(), "Profile: {name}".to_string());
        m.insert("{n} hedef, {size} boşaltıldı".to_string(), "{n} targets, {size} freed".to_string());
        m.insert("Kıyaslama iş parçacığı sonuç göndermeden kapandı.".to_string(), "Benchmark thread closed without sending a result.".to_string());
        m.insert("✓ Tur oluşturuldu: {id}".to_string(), "✓ Round created: {id}".to_string());
        m.insert("✓ Koşu eklendi: {run} (sıra {order}, {samples} örnek)".to_string(), "✓ Run added: {run} (order {order}, {samples} samples)".to_string());
        m.insert("Koşu eklendi: {run} ({samples} örnek)".to_string(), "Run added: {run} ({samples} samples)".to_string());
        m.insert("Log aralığı (ms)".to_string(), "Log interval (ms)".to_string());
        m.insert("Log süresi (s)".to_string(), "Log duration (s)".to_string());
        m.insert("Isınma (s)".to_string(), "Warmup (s)".to_string());
        m.insert("{game} · {scene} / {created} · eşik {threshold}%".to_string(), "{game} · {scene} / {created} · threshold {threshold}%".to_string());
        m.insert("Ayarlar: {settings} (sha256: {hash}) · Çözünürlük: {resolution} · Log aralığı: {interval} ms · Isınma: {warmup} s · Eşik: {threshold}%".to_string(), "Settings: {settings} (sha256: {hash}) · Resolution: {resolution} · Log interval: {interval} ms · Warmup: {warmup} s · Threshold: {threshold}%".to_string());
        m.insert("Log süresi: {duration} s".to_string(), "Log duration: {duration} s".to_string());
        m.insert("Sürümler: {versions}".to_string(), "Versions: {versions}".to_string());
        m.insert("Not: {n}".to_string(), "Note: {n}".to_string());
        m.insert("✓ Oturum {session} geri alındı ({changes} değişiklik, {ops} işlem).".to_string(), "✓ Session {session} rolled back ({changes} changes, {ops} operations).".to_string());
        m.insert("oturum {session}".to_string(), "session {session}".to_string());
        m.insert("Geri alma iş parçacığı sonuç göndermeden kapandı.".to_string(), "Rollback thread closed without sending a result.".to_string());
        m.insert("{state} · {created} · {changes} değişiklik · {pid}".to_string(), "{state} · {created} · {changes} changes · {pid}".to_string());
        m.insert("Gözlem iş parçacığı sonuç göndermeden kapandı.".to_string(), "Observation thread closed without sending a result.".to_string());
        m.insert("durduruldu (çıkış kodu {code})".to_string(), "stopped (exit code {code})".to_string());
        m.insert("İzolasyon iş parçacığı sonuç göndermeden kapandı.".to_string(), "Isolation thread closed without sending a result.".to_string());
        m.insert("✓ IRQ uygulandı: oturum {session}; {command}".to_string(), "✓ IRQ applied: session {session}; {command}".to_string());
        m.insert("✓ {lines} hat uygulandı | {session} | {rollback}: oyunmodu geri-al --oturum {session_id} --uygula".to_string(), "✓ {lines} lines applied | {session} | {rollback}: oyunmodu geri-al --oturum {session_id} --uygula".to_string());
        m.insert("✗ {what} · {session} · {error}: {rollback}: oyunmodu geri-al --oturum {session_id} --uygula".to_string(), "✗ {what} · {session} · {error}: {rollback}: oyunmodu geri-al --oturum {session_id} --uygula".to_string());
        m.insert("oturum {session_id}, {lines} hat".to_string(), "session {session_id}, {lines} lines".to_string());
        m.insert(", çıkış kodu {code}".to_string(), ", exit code {code}".to_string());
        m.insert("IRQ iş parçacığı sonuç göndermeden kapandı.".to_string(), "IRQ thread closed without sending a result.".to_string());
        m.insert("{name} sayı değil: '{value}'".to_string(), "{name} is not a number: '{value}'".to_string());
        m.insert("{name} pozitif tam sayı değil: '{value}'".to_string(), "{name} is not a positive integer: '{value}'".to_string());
        m.insert("Geçersiz IRQ numarası: '{part}'".to_string(), "Invalid IRQ number: '{part}'".to_string());
        m.insert("IRQ numarası 1-65535 aralığında olmalı: {n}".to_string(), "IRQ number must be in range 1-65535: {n}".to_string());
        m.insert("En az bir IRQ numarası girin.".to_string(), "Enter at least one IRQ number.".to_string());
        m.insert("Mod:".to_string(), "Mode:".to_string());
        m.insert("VRAM:".to_string(), "VRAM:".to_string());
        m.insert("Tweak'ler".to_string(), "Tweaks".to_string());
        m.insert("Shader Cache".to_string(), "Shader Cache".to_string());
        m.insert("JSON:".to_string(), "JSON:".to_string());
        m.insert("Oyun tweak'leri: {game}".to_string(), "Game tweaks: {game}".to_string());
        m
    })
}

/// Translate a string. Falls back to the original (Turkish) text.
pub fn tr(text: &str) -> String {
    if current() == "tr" {
        return text.to_string();
    }
    en_map()
        .get(text)
        .cloned()
        .unwrap_or_else(|| text.to_string())
}

pub fn tr_fmt(text: &str) -> String {
    tr(text)
}

/// Çeviri anahtarını alır ve `{ad}` yer tutucularını verilen değerlerle
/// değiştirir. Örn. `tr_with("{n} paket", &[("n", "3")])`.
pub fn tr_with(text: &str, vars: &[(&str, &str)]) -> String {
    if current() == "tr" {
        return replace_vars(text, vars);
    }
    translate_with_map(text, en_map(), vars)
}

fn translate_with_map(text: &str, map: &HashMap<String, String>, vars: &[(&str, &str)]) -> String {
    let translated = map.get(text).map(String::as_str).unwrap_or(text);
    replace_vars(translated, vars)
}

fn replace_vars(text: &str, vars: &[(&str, &str)]) -> String {
    let mut out = text.to_string();
    for (key, value) in vars {
        out = out.replace(&format!("{{{key}}}"), value);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn english_map_translates_dynamic_messages_and_formats_placeholders() {
        let map = en_map();
        let out = translate_with_map(
            "işlem #{n} başarısız: {message}",
            map,
            &[("n", "2"), ("message", "izin yok")],
        );
        assert_eq!(out, "operation #2 failed: izin yok");
        let out = translate_with_map(
            "Ağ: ↓ {down}/s  ↑ {up}/s | Disk I/O: R {read}/s  W {write}/s",
            map,
            &[("down", "1"), ("up", "2"), ("read", "3"), ("write", "4")],
        );
        assert_eq!(out, "Network: ↓ 1/s  ↑ 2/s | Disk I/O: R 3/s  W 4/s");
        let out = translate_with_map(
            "✓ Oturum {session} geri alındı ({changes} değişiklik, {ops} işlem).",
            map,
            &[("session", "s1"), ("changes", "2"), ("ops", "3")],
        );
        assert_eq!(out, "✓ Session s1 rolled back (2 changes, 3 operations).");
        // Bilinmeyen anahtar Türkçe kalır; yer tutucular yine de doldurulur.
        assert_eq!(
            translate_with_map("Bilinmeyen {x}", map, &[("x", "1")]),
            "Bilinmeyen 1"
        );
        // Sık kullanılan dinamik anahtarların İngilizce karşılığı boş olmamalı.
        for key in [
            "Arka plan işlemi sürüyor; tamamlanmasını bekleyin.",
            "Dosya adı veya yolu:",
            "Rapor kaydedildi",
            "Temizleme",
            "Yük",
            "İşlem uygulanıyor...",
        ] {
            let v = map
                .get(key)
                .unwrap_or_else(|| panic!("eksik anahtar: {key}"));
            assert!(!v.trim().is_empty(), "boş çeviri: {key}");
            assert_ne!(v, key, "çevrilmemiş anahtar: {key}");
        }
    }
}
