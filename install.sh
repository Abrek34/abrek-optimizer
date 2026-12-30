#!/usr/bin/env bash
# Abrek Optimizer — kurulum / kaldırma betiği (CLI + GUI ortak).
#
#   ./install.sh                 # sistem paketleri + kullanıcı kurulumu (etkileşimli)
#   ./install.sh --gaming-tools  # oyun araçlarını da kur (gamemode, mangohud, ...)
#   ./install.sh --yes           # etkileşimsiz kurulum
#   ./install.sh --system-only   # sistem paketleri + root yardımcı (sudo/root ile)
#   ./install.sh --skip-system   # yalnız kullanıcı kurulumu (.venv, pip, menü)
#   ./install.sh --install-helper # yalnız ayrıcalıklı yardımcıyı kur (pkexec)
#   ./install.sh --remove-helper # yalnız ayrıcalıklı yardımcıyı kaldır
#   ./install.sh --check-missing # eksik paketleri + yardımcı durumunu listele
#   ./install.sh --uninstall     # kullanıcı kurulumunu kaldır (.venv dahil)
#
# Ayrıcalıklı işlemler NOPASSWD sudoers yerine pkexec ile çalışan root sahipli
# /usr/local/lib/abrek-optimizer/privhelper.py yardımcısı üzerinden yürütülür.
set -euo pipefail

APP_NAME="Abrek Optimizer"
PROJECT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
BIN_DIR="$HOME/.local/bin"
APP_DIR="$HOME/.local/share/applications"
ICON_DIR="$HOME/.local/share/icons/hicolor/scalable/apps"
WRAPPER="$BIN_DIR/abrek-optimizer"
DESKTOP_FILE="$APP_DIR/AbrekOptimizer.desktop"
ICON_FILE="$ICON_DIR/abrek-optimizer.svg"
HELPER_SOURCE="$PROJECT_DIR/abrekoptimizer/privhelper.py"
HELPER_DIR="/usr/local/lib/abrek-optimizer"
HELPER_FILE="$HELPER_DIR/privhelper.py"
LEGACY_SUDOERS="/etc/sudoers.d/90-abrek-optimizer"

ASSUME_YES=0
SKIP_SYSTEM=0
SYSTEM_ONLY=0
WITH_GAMING=0
SKIP_HELPER=0
DO_INSTALL_HELPER=0
DO_REMOVE_HELPER=0
DO_UNINSTALL=0
KEEP_VENV=0
CHECK_MISSING=0
SHOW_HELP=0

usage() {
    cat <<EOF
${APP_NAME} kurulum betiği

Kullanım: ./install.sh [seçenekler]

  -y, --yes             Etkileşimsiz kurulum
      --gaming-tools    Oyun araçlarını da kur: gamemode, mangohud, gamescope,
                        scx-scheds, cachyos-settings, proton-cachyos, ananicy-cpp...
      --skip-system     Sistem adımını atla (yalnız kullanıcı kurulumu: .venv, pip, menü)
      --system-only     Sistem paketlerini ve ayrıcalıklı yardımcıyı kur (sudo/root)
      --skip-helper     Ayrıcalıklı yardımcıyı (privhelper) kurma
      --install-helper  Yalnız ayrıcalıklı yardımcıyı kur ve çık (sudo/root)
      --remove-helper   Yalnız ayrıcalıklı yardımcıyı ve eski sudoers kuralını kaldır
      --check-missing   Eksik paketleri + yardımcı durumunu makine okunur listele
      --uninstall       Kullanıcı kurulumunu kaldır (komut, menü girdisi, ikon, .venv)
      --keep-venv       --uninstall ile .venv klasörünü koru
  -h, --help            Bu yardımı göster

Ayrıcalıklı işlemler NOPASSWD sudoers yerine pkexec ile çalışan root sahipli
/usr/local/lib/abrek-optimizer/privhelper.py yardımcısı üzerinden yürütülür.
EOF
}

log()  { echo "[${APP_NAME}] $*"; }
warn() { echo "[${APP_NAME}] UYARI: $*" >&2; }
err()  { echo "[${APP_NAME}] HATA: $*" >&2; }

while [ $# -gt 0 ]; do
    case "$1" in
        -y|--yes)          ASSUME_YES=1 ;;
        --skip-system)     SKIP_SYSTEM=1 ;;
        --system-only)     SYSTEM_ONLY=1 ;;
        --gaming-tools)    WITH_GAMING=1 ;;
        --skip-helper)     SKIP_HELPER=1 ;;
        --install-helper)  DO_INSTALL_HELPER=1 ;;
        --remove-helper)   DO_REMOVE_HELPER=1 ;;
        --check-missing)   CHECK_MISSING=1 ;;
        --uninstall)       DO_UNINSTALL=1 ;;
        --keep-venv)       KEEP_VENV=1 ;;
        -h|--help)         SHOW_HELP=1 ;;
        *)
            err "Bilinmeyen seçenek: $1"
            usage >&2
            exit 2
            ;;
    esac
    shift
done

if [ "$SHOW_HELP" = 1 ]; then
    usage
    exit 0
fi

# ---------------------------------------------------------------------------
# Paket yöneticisi yardımcıları
# ---------------------------------------------------------------------------

detect_pm() {
    local pm
    for pm in apt-get dnf pacman zypper; do
        if command -v "$pm" >/dev/null 2>&1; then
            echo "$pm"
            return 0
        fi
    done
    echo ""
}

distro_name() {
    local name="Linux"
    if [ -r /etc/os-release ]; then
        # shellcheck disable=SC1091
        name="$(. /etc/os-release 2>/dev/null && echo "${PRETTY_NAME:-${NAME:-Linux}}" || echo Linux)"
    fi
    echo "$name"
}

# Yetki gerektiren komutları çalıştırır (root ise doğrudan, değilse sudo ile).
pm_run() {
    if [ "$(id -u)" -eq 0 ]; then
        "$@"
        return $?
    fi
    if ! command -v sudo >/dev/null 2>&1; then
        err "sudo bulunamadı — yönetici izni gerekiyor: $*"
        return 1
    fi
    sudo "$@"
}

load_packages() {
    local pm="$1"
    CORE_PKGS=()
    QT_PKGS=()
    GAMING_PKGS=()
    case "$pm" in
        pacman)
            CORE_PKGS=(python python-pip)
            QT_PKGS=(
                libxcb xcb-util-cursor xcb-util-wm xcb-util-image xcb-util-keysyms xcb-util-renderutil
                libxkbcommon libxkbcommon-x11 libxi libxcomposite libxdamage libxrandr libxtst
                libxcursor libcups libgl libegl mesa libdrm nss nspr fontconfig freetype2 dbus libx11
            )
            GAMING_PKGS=(
                gamemode lib32-gamemode mangohud lib32-mangohud gamescope scx-scheds
                cachyos-settings proton-cachyos ananicy-cpp irqbalance
            )
            ;;
        apt-get)
            CORE_PKGS=(python3 python3-venv python3-pip)
            QT_PKGS=(
                libxcb-cursor0 libxcb-xinerama0 libxcb-icccm4 libxcb-image0 libxcb-keysyms1
                libxcb-randr0 libxcb-render-util0 libxcb-shape0 libxcb-xkb1 libxkbcommon-x11-0
                libegl1 libgl1 libxcomposite1 libxdamage1 libxrandr2 libxtst6 libnss3 libnspr4
                libcups2 libdbus-1-3 libfontconfig1
            )
            GAMING_PKGS=(gamemode mangohud gamescope)
            ;;
        dnf)
            CORE_PKGS=(python3 python3-pip)
            QT_PKGS=(
                xcb-util-cursor xcb-util-wm xcb-util-image xcb-util-keysyms xcb-util-renderutil
                libxkbcommon-x11 libXcomposite libXdamage libXrandr libXtst libXcursor libnss3
                libnspr4 cups-libs dbus-libs fontconfig freetype mesa-libEGL mesa-libGL
            )
            GAMING_PKGS=(gamemode mangohud gamescope)
            ;;
        zypper)
            CORE_PKGS=(python3 python3-pip python3-venv)
            QT_PKGS=(
                libxcb-cursor0 xcb-util-wm xcb-util-image xcb-util-keysyms xcb-util-renderutil
                libxkbcommon-x11-0 libXcomposite1 libXdamage1 libXrandr2 libXtst6 libXcursor1
                mozilla-nss libcups2 dbus-1 fontconfig libEGL1 libGL1
            )
            GAMING_PKGS=(gamemode mangohud gamescope)
            ;;
    esac
}

pm_is_installed() {
    local pm="$1" pkg="$2"
    case "$pm" in
        pacman)
            pacman -Q "$pkg" >/dev/null 2>&1
            ;;
        apt-get)
            [ "$(dpkg-query -W -f='${Status}' "$pkg" 2>/dev/null || true)" = "install ok installed" ]
            ;;
        dnf|zypper)
            rpm -q "$pkg" >/dev/null 2>&1
            ;;
        *)
            return 1
            ;;
    esac
}

# Paket depoda var mı? (pacman/apt için kesin; dnf/zypper için iyimser)
pm_available() {
    local pm="$1" pkg="$2"
    case "$pm" in
        pacman) pacman -Si "$pkg" >/dev/null 2>&1 ;;
        apt-get) apt-cache show "$pkg" >/dev/null 2>&1 ;;
        *) return 0 ;;
    esac
}

# Depo listelerini hazırlar (yalnız eksik paket varsa çağrılır).
prepare_pm_lists() {
    local pm="$1"
    case "$pm" in
        apt-get)
            log "Paket listeleri güncelleniyor (apt-get update)..."
            if ! pm_run apt-get update -qq; then
                warn "apt-get update tamamlanamadı (önbellek listeleri kullanılacak)."
            fi
            ;;
        pacman)
            if ! compgen -G "/var/lib/pacman/sync/*.db" >/dev/null 2>&1; then
                log "Pacman veritabanı ilk kez indiriliyor..."
                if ! pm_run pacman -Sy --noconfirm; then
                    warn "pacman -Sy tamamlanamadı."
                fi
            fi
            ;;
        zypper)
            pm_run zypper --non-interactive --gpg-auto-import-keys refresh >/dev/null 2>&1 || true
            ;;
    esac
}

pm_install_batch() {
    local pm="$1"
    shift
    if [ $# -eq 0 ]; then
        return 0
    fi
    case "$pm" in
        pacman)
            pm_run pacman -S --needed --noconfirm "$@"
            ;;
        apt-get)
            pm_run env DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends "$@"
            ;;
        dnf)
            pm_run dnf install -y "$@"
            ;;
        zypper)
            pm_run zypper --non-interactive install "$@"
            ;;
        *)
            return 1
            ;;
    esac
}

# Bir paket grubunu kurar. Toplu kurulum başarısız olursa tek tek dener;
# depoda bulunmayan/opsiyonel paketler yüzünden tüm kurulumu durdurmaz.
install_group() {
    local pm="$1" title="$2"
    shift 2
    local all=("$@")
    local missing=() installable=() p

    for p in "${all[@]}"; do
        if ! pm_is_installed "$pm" "$p"; then
            missing+=("$p")
        fi
    done
    if [ "${#missing[@]}" -eq 0 ]; then
        log "${title}: tümü zaten kurulu."
        return 0
    fi

    for p in "${missing[@]}"; do
        if pm_available "$pm" "$p"; then
            installable+=("$p")
        else
            warn "Depoda bulunmayan paket atlanıyor: $p"
        fi
    done

    if [ "${#installable[@]}" -gt 0 ]; then
        log "${title} kuruluyor: ${installable[*]}"
        if ! pm_install_batch "$pm" "${installable[@]}"; then
            warn "Toplu kurulum tamamlanamadı — paketler tek tek denenecek."
            for p in "${installable[@]}"; do
                if pm_is_installed "$pm" "$p"; then
                    continue
                fi
                if ! pm_install_batch "$pm" "$p"; then
                    warn "Paket kurulamadı: $p"
                fi
            done
        fi
    fi

    local final_missing=()
    for p in "${all[@]}"; do
        if ! pm_is_installed "$pm" "$p"; then
            final_missing+=("$p")
        fi
    done
    if [ "${#final_missing[@]}" -gt 0 ]; then
        warn "${title}: kurulamayan paketler: ${final_missing[*]}"
    else
        log "${title}: tamam."
    fi
    return 0
}

# Seçili gruplarda kurulu olmayan paket var mı?
needs_any_missing() {
    local pm="$1" p
    load_packages "$pm"
    for p in "${CORE_PKGS[@]}" "${QT_PKGS[@]}"; do
        if ! pm_is_installed "$pm" "$p"; then
            return 0
        fi
    done
    if [ "$WITH_GAMING" = 1 ]; then
        for p in "${GAMING_PKGS[@]}"; do
            if ! pm_is_installed "$pm" "$p"; then
                return 0
            fi
        done
    fi
    return 1
}

install_system_groups() {
    local pm="$1"
    if [ -z "$pm" ]; then
        warn "Desteklenen paket yöneticisi bulunamadı (apt-get/dnf/pacman/zypper)."
        return 1
    fi
    load_packages "$pm"
    if needs_any_missing "$pm"; then
        prepare_pm_lists "$pm"
    fi
    install_group "$pm" "Temel sistem paketleri (Python/pip)" "${CORE_PKGS[@]}"
    install_group "$pm" "Qt/X11/Wayland kütüphaneleri" "${QT_PKGS[@]}"
    if [ "$WITH_GAMING" = 1 ]; then
        install_group "$pm" "Oyun araçları" "${GAMING_PKGS[@]}"
    fi
    return 0
}

verify_python() {
    if ! command -v python3 >/dev/null 2>&1; then
        err "python3 bulunamadı. Lütfen elle kurun: pacman -S python / apt install python3"
        return 1
    fi
    if ! python3 -c "import venv, ensurepip" >/dev/null 2>&1; then
        err "python3 'venv/ensurepip' modülü yok. Debian/Ubuntu: sudo apt install python3-venv"
        return 1
    fi
    return 0
}

helper_trusted() {
    local f="${1:-$HELPER_FILE}" owner perm d dperm downer
    [ -f "$f" ] || return 1
    [ ! -L "$f" ] || return 1
    [ -x "$f" ] || return 1
    owner="$(stat -c '%u' "$f" 2>/dev/null || echo '')"
    perm="$(stat -c '%a' "$f" 2>/dev/null || echo '')"
    [ "$owner" = "0" ] || return 1
    [[ "$perm" =~ ^[0-7]+$ ]] || return 1
    (( (8#$perm & 8#022) == 0 )) || return 1
    d="$(dirname "$f")"
    while [ -n "$d" ] && [ "$d" != "/" ] && [ "$d" != "." ]; do
        [ -d "$d" ] && [ ! -L "$d" ] || return 1
        downer="$(stat -c '%u' "$d" 2>/dev/null || echo '')"
        dperm="$(stat -c '%a' "$d" 2>/dev/null || echo '')"
        [ "$downer" = "0" ] || return 1
        [[ "$dperm" =~ ^[0-7]+$ ]] || return 1
        (( (8#$dperm & 8#022) == 0 )) || return 1
        d="$(dirname "$d")"
    done
    return 0
}

remove_legacy_sudoers() {
    [ -f "$LEGACY_SUDOERS" ] || return 0
    warn "Eski NOPASSWD sudoers kuralı bulundu: $LEGACY_SUDOERS — kaldırılıyor."
    if pm_run rm -f "$LEGACY_SUDOERS"; then
        log "Eski sudoers kuralı kaldırıldı."
    else
        warn "Eski sudoers kuralı kaldırılamadı: elle silin: sudo rm -f $LEGACY_SUDOERS"
    fi
}

install_helper() {
    if [ ! -f "$HELPER_SOURCE" ]; then
        err "Yardımcı kaynağı bulunamadı: $HELPER_SOURCE"
        return 1
    fi
    log "Ayrıcalıklı yardımcı kuruluyor: $HELPER_FILE"
    if ! pm_run install -d -m 0755 -o root -g root "$HELPER_DIR"; then
        err "Yardımcı klasörü oluşturulamadı: $HELPER_DIR"
        return 1
    fi
    if ! pm_run install -m 0755 -o root -g root "$HELPER_SOURCE" "$HELPER_FILE"; then
        err "Yardımcı yazılamadı: $HELPER_FILE"
        return 1
    fi
    remove_legacy_sudoers
    if ! helper_trusted "$HELPER_FILE"; then
        warn "Yardımcı kuruldu ama sahiplik/izin doğrulanamadı (root sahipli 0755 olmalı): $HELPER_FILE"
        return 1
    fi
    log "Ayrıcalıklı yardımcı kuruldu (root, 0755): $HELPER_FILE"
    return 0
}

remove_helper() {
    local rc=0
    if [ -e "$HELPER_FILE" ]; then
        if pm_run rm -f "$HELPER_FILE"; then
            log "Ayrıcalıklı yardımcı kaldırıldı: $HELPER_FILE"
            pm_run rmdir "$HELPER_DIR" >/dev/null 2>&1 || true
        else
            warn "Yardımcı silinemedi: $HELPER_FILE"
            rc=1
        fi
    else
        log "Ayrıcalıklı yardımcı zaten kurulu değil: $HELPER_FILE"
    fi
    remove_legacy_sudoers || true
    return "$rc"
}

# ---------------------------------------------------------------------------
# Eksik paket raporu (GUI ve otomasyon için makine okunur)
#   pm <pacman|apt-get|dnf|zypper|>
#   distro <ad>
#   python 0|1
#   venv 0|1
#   missing <core|qt|gaming> <paket>
# ---------------------------------------------------------------------------
check_missing() {
    local pm distro has_py=0 has_venv=0 filter_avail=0 p
    pm="$(detect_pm)"
    distro="$(distro_name)"
    if command -v python3 >/dev/null 2>&1; then
        has_py=1
        if python3 -c "import venv, ensurepip" >/dev/null 2>&1; then
            has_venv=1
        fi
    fi
    echo "pm ${pm}"
    echo "distro ${distro}"
    echo "python ${has_py}"
    echo "venv ${has_venv}"
    if helper_trusted "$HELPER_FILE"; then
        echo "helper 1"
    else
        echo "helper 0"
    fi
    if [ -z "$pm" ]; then
        return 0
    fi
    load_packages "$pm"
    case "$pm" in
        pacman)
            if pacman -Si python >/dev/null 2>&1; then
                filter_avail=1
            fi
            ;;
        apt-get)
            if apt-cache show python3 >/dev/null 2>&1; then
                filter_avail=1
            fi
            ;;
    esac

    _emit_missing() {
        local group="$1"
        shift
        local pkg
        for pkg in "$@"; do
            if pm_is_installed "$pm" "$pkg"; then
                continue
            fi
            if [ "$filter_avail" = 1 ] && ! pm_available "$pm" "$pkg"; then
                continue
            fi
            echo "missing ${group} ${pkg}"
        done
    }
    _emit_missing core "${CORE_PKGS[@]}"
    _emit_missing qt "${QT_PKGS[@]}"
    _emit_missing gaming "${GAMING_PKGS[@]}"
}

# ---------------------------------------------------------------------------
# Kullanıcı seviyesi kurulum
# ---------------------------------------------------------------------------
install_user_files() {
    cd "$PROJECT_DIR"

    if [ ! -f .venv/pyvenv.cfg ] || [ ! -x .venv/bin/python ] \
        || ! .venv/bin/python -c "import sys" >/dev/null 2>&1; then
        log "Sanal ortam (.venv) oluşturuluyor..."
        rm -rf .venv
        python3 -m venv .venv
    fi
    if ! .venv/bin/python -m pip --version >/dev/null 2>&1; then
        log "pip eksik — sanal ortam yeniden oluşturuluyor..."
        rm -rf .venv
        python3 -m venv .venv
    fi

    log "pip güncelleniyor..."
    if ! .venv/bin/python -m pip install --disable-pip-version-check --upgrade pip wheel; then
        warn "pip/wheel güncellenemedi (mevcut sürümle devam ediliyor)."
    fi
    log "Uygulama ve bağımlılıklar kuruluyor (pip install -e .)..."
    .venv/bin/python -m pip install --disable-pip-version-check -e .

    # Wrapper: ~/.local/bin/abrek-optimizer
    mkdir -p "$BIN_DIR"
    cat > "$WRAPPER" <<EOF
#!/usr/bin/env bash
# Oluşturuldu: ${PROJECT_DIR}/install.sh — silinmesi güvenli.
exec "${PROJECT_DIR}/.venv/bin/python" -m abrekoptimizer "\$@"
EOF
    chmod 0755 "$WRAPPER"

    # Desktop dosyası + ikon
    mkdir -p "$APP_DIR" "$ICON_DIR"
    sed -e "s|^Exec=.*|Exec=\"$WRAPPER\"|" -e "s|^TryExec=.*|TryExec=$WRAPPER|" \
        "$PROJECT_DIR/AbrekOptimizer.desktop" > "$DESKTOP_FILE"
    chmod 0644 "$DESKTOP_FILE"
    if [ -f "$PROJECT_DIR/assets/abrek-optimizer.svg" ]; then
        install -Dm644 "$PROJECT_DIR/assets/abrek-optimizer.svg" "$ICON_FILE"
    fi
    if command -v update-desktop-database >/dev/null 2>&1; then
        update-desktop-database "$APP_DIR" >/dev/null 2>&1 || true
    fi
    log "Komut: $WRAPPER"
    log "Menü girdisi: $DESKTOP_FILE"
}

uninstall_user_files() {
    log "${APP_NAME} kullanıcı kurulumu kaldırılıyor..."
    rm -f "$WRAPPER" "$DESKTOP_FILE" "$ICON_FILE"

    # Eski sürümden kalan NOPASSWD kuralı varsa temizle (yeni sürüm yazmaz).
    if [ -f "$LEGACY_SUDOERS" ]; then
        if [ "$(id -u)" -eq 0 ]; then
            rm -f "$LEGACY_SUDOERS" && log "Eski sudoers kuralı silindi."
        elif command -v sudo >/dev/null 2>&1 && sudo -n true 2>/dev/null; then
            sudo -n rm -f "$LEGACY_SUDOERS" && log "Eski sudoers kuralı silindi."
        else
            log "NOT: Eski sudoers kuralını silmek için: sudo rm -f $LEGACY_SUDOERS"
        fi
    fi

    if [ "$KEEP_VENV" = 0 ]; then
        if [ -d "$PROJECT_DIR/.venv" ]; then
            rm -rf "$PROJECT_DIR/.venv"
            log "Sanal ortam silindi (.venv)."
        fi
    else
        log "Sanal ortam korundu (.venv)."
    fi

    if command -v update-desktop-database >/dev/null 2>&1; then
        update-desktop-database "$APP_DIR" >/dev/null 2>&1 || true
    fi
    log "Kaldırma tamam. Proje klasörü ve ayarlar korunuyor: $PROJECT_DIR"
}

# ---------------------------------------------------------------------------
# Ana akış
# ---------------------------------------------------------------------------
SYS_PM="$(detect_pm)"

if [ "$DO_INSTALL_HELPER" = 1 ]; then
    install_helper
    exit $?
fi

if [ "$DO_REMOVE_HELPER" = 1 ]; then
    remove_helper
    exit $?
fi

if [ "$CHECK_MISSING" = 1 ]; then
    check_missing
    exit 0
fi

if [ "$DO_UNINSTALL" = 1 ]; then
    uninstall_user_files
    if [ "$(id -u)" -eq 0 ]; then
        remove_helper || warn "Ayrıcalıklı yardımcı tamamen kaldırılamadı."
    elif [ -e "$HELPER_FILE" ] || [ -f "$LEGACY_SUDOERS" ]; then
        warn "Sistem yardımcısı/eski sudoers hâlâ kurulu. Kaldırmak için: sudo $0 --remove-helper"
    fi
    exit 0
fi

if [ "$SYSTEM_ONLY" = 1 ]; then
    if [ -n "$SYS_PM" ]; then
        if ! install_system_groups "$SYS_PM"; then
            err "Sistem paketleri kurulamadı."
            exit 1
        fi
    else
        warn "Desteklenen paket yöneticisi bulunamadı — sistem paketleri adımı atlandı."
    fi
    if [ "$SKIP_HELPER" = 0 ]; then
        if ! install_helper; then
            err "Ayrıcalıklı yardımcı kurulamadı."
            exit 1
        fi
    else
        log "Ayrıcalıklı yardımcı kurulumu atlandı (--skip-helper)."
    fi
    if ! verify_python; then
        exit 1
    fi
    exit 0
fi

# 1) Sistem bağımlılıkları + ayrıcalıklı yardımcı
if [ "$SKIP_SYSTEM" = 0 ]; then
    if [ -n "$SYS_PM" ]; then
        install_system_groups "$SYS_PM" || warn "Sistem paketleri tam olarak kurulamadı."
    else
        warn "Desteklenen paket yöneticisi bulunamadı — sistem paketleri adımı atlandı."
    fi
    if [ "$SKIP_HELPER" = 0 ]; then
        log "Ayrıcalıklı yardımcı kuruluyor (sudo şifresi gerekebilir)..."
        if ! install_helper; then
            warn "Ayrıcalıklı yardımcı kurulamadı — ayrıcalıklı işlemler terminal (sudo) ile yapılır."
        fi
    else
        log "Ayrıcalıklı yardımcı kurulumu atlandı (--skip-helper)."
    fi
else
    log "Sistem adımı atlandı (--skip-system)."
fi

if ! verify_python; then
    exit 1
fi

# 2) Kullanıcı seviyesi kurulum (.venv, pip, komut, menü girdisi, ikon)
install_user_files

# 3) PATH notu
case ":$PATH:" in
    *":$BIN_DIR:"*) ;;
    *)
        log "NOT: '$BIN_DIR' PATH'te değil. Şunu ekleyin:"
        log "    export PATH=\"\$HOME/.local/bin:\$PATH\""
        ;;
esac

log "Kurulum tamam. Çalıştır: abrek-optimizer  (veya ./run.sh)"
