#!/usr/bin/env bash
# Abrek Optimizer — kurulum / kaldırma betiği (CLI + GUI ortak).
#
#   ./install.sh                 # sistem paketleri + kullanıcı kurulumu (etkileşimli)
#   ./install.sh --gaming-tools  # oyun araçlarını da kur (gamemode, mangohud, ...)
#   ./install.sh --yes           # etkileşimsiz (sudoers sorusu sorulmaz)
#   ./install.sh --system-only   # yalnız sistem paketleri (root/sudo ile)
#   ./install.sh --skip-system   # yalnız kullanıcı kurulumu (.venv, pip, menü)
#   ./install.sh --check-missing # eksik paketleri listele (GUI/otomasyon)
#   ./install.sh --uninstall     # kullanıcı kurulumunu kaldır (.venv dahil)
#   ./install.sh --add-sudoers   # yalnız NOPASSWD sudoers kuralını ekle
set -euo pipefail

APP_NAME="Abrek Optimizer"
PROJECT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
BIN_DIR="$HOME/.local/bin"
APP_DIR="$HOME/.local/share/applications"
ICON_DIR="$HOME/.local/share/icons/hicolor/scalable/apps"
WRAPPER="$BIN_DIR/abrek-optimizer"
DESKTOP_FILE="$APP_DIR/AbrekOptimizer.desktop"
ICON_FILE="$ICON_DIR/abrek-optimizer.svg"
SUDOERS_FILE="/etc/sudoers.d/90-abrek-optimizer"

ASSUME_YES=0
SKIP_SYSTEM=0
SYSTEM_ONLY=0
WITH_GAMING=0
SUDOERS_MODE="ask"          # ask | yes | no
DO_UNINSTALL=0
KEEP_VENV=0
CHECK_MISSING=0
LEGACY_ADD_SUDOERS=0
SHOW_HELP=0

usage() {
    cat <<EOF
${APP_NAME} kurulum betiği

Kullanım: ./install.sh [seçenekler]

  -y, --yes            Etkileşimsiz kurulum (sudoers kuralı sorulmaz)
      --gaming-tools   Oyun araçlarını da kur: gamemode, mangohud, gamescope,
                       scx-scheds, cachyos-settings, proton-cachyos, ananicy-cpp...
      --skip-system    Sistem paketleri adımını atla (yalnız kullanıcı kurulumu)
      --system-only    Yalnız sistem paketlerini kur (sudo/root ile; GUI kullanır)
      --sudoers        NOPASSWD sudoers kuralını ekle (güvenlik riski — isteğe bağlı)
      --no-sudoers     NOPASSWD sudoers kuralını ekleme / sorma
      --check-missing  Eksik paketleri makine okunur biçimde listele ve çık
      --uninstall      Kullanıcı kurulumunu kaldır (komut, menü girdisi, ikon, .venv)
      --keep-venv      --uninstall ile .venv klasörünü koru
      --add-sudoers    Yalnız sudoers kuralını ekle ve çık (eski seçenek)
  -h, --help           Bu yardımı göster
EOF
}

log()  { echo "[${APP_NAME}] $*"; }
warn() { echo "[${APP_NAME}] UYARI: $*" >&2; }
err()  { echo "[${APP_NAME}] HATA: $*" >&2; }

while [ $# -gt 0 ]; do
    case "$1" in
        -y|--yes)         ASSUME_YES=1 ;;
        --skip-system)    SKIP_SYSTEM=1 ;;
        --system-only)    SYSTEM_ONLY=1 ;;
        --gaming-tools)   WITH_GAMING=1 ;;
        --sudoers)        SUDOERS_MODE="yes" ;;
        --no-sudoers)     SUDOERS_MODE="no" ;;
        --check-missing)  CHECK_MISSING=1 ;;
        --uninstall)      DO_UNINSTALL=1 ;;
        --keep-venv)      KEEP_VENV=1 ;;
        --add-sudoers)    LEGACY_ADD_SUDOERS=1 ;;
        -h|--help)        SHOW_HELP=1 ;;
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

add_sudoers_rule() {
    local target_user="${SUDO_USER:-$USER}"
    local bins="" b p tmp
    for b in pacman apt-get dnf zypper journalctl systemctl sysctl tee find pkill gpasswd touch rm mv mkdir chmod; do
        p="$(command -v "$b" 2>/dev/null || true)"
        if [ -n "$p" ]; then
            bins="${bins:+$bins, }$p"
        fi
    done
    if [ -z "$bins" ]; then
        warn "sudoers kuralı için izin verilecek komut bulunamadı."
        return 1
    fi
    if [ "$(id -u)" -ne 0 ] && ! command -v sudo >/dev/null 2>&1; then
        warn "sudo bulunamadı — sudoers kuralı eklenemiyor."
        return 1
    fi
    tmp="$(mktemp)"
    echo "$target_user ALL=(root) NOPASSWD: $bins" > "$tmp"
    chmod 0440 "$tmp"
    if command -v visudo >/dev/null 2>&1; then
        if ! visudo -cf "$tmp" >/dev/null 2>&1; then
            rm -f "$tmp"
            warn "sudoers kuralı doğrulanamadı (visudo -cf)."
            return 1
        fi
    fi
    if pm_run install -m 0440 "$tmp" "$SUDOERS_FILE"; then
        rm -f "$tmp"
        log "Sudoers kuralı kuruldu: $SUDOERS_FILE ($target_user)"
        return 0
    fi
    rm -f "$tmp"
    warn "Sudoers kuralı yazılamadı: $SUDOERS_FILE"
    return 1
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

    if [ -f "$SUDOERS_FILE" ]; then
        if [ "$(id -u)" -eq 0 ]; then
            if rm -f "$SUDOERS_FILE"; then
                log "Sudoers kuralı silindi."
            else
                warn "Sudoers kuralı silinemedi: $SUDOERS_FILE"
            fi
        elif command -v sudo >/dev/null 2>&1 && sudo -n true 2>/dev/null; then
            if sudo -n rm -f "$SUDOERS_FILE"; then
                log "Sudoers kuralı silindi."
            fi
        elif [ -t 0 ] && command -v sudo >/dev/null 2>&1; then
            log "Sudoers kuralı siliniyor (sudo şifresi gerekli)..."
            if sudo rm -f "$SUDOERS_FILE"; then
                log "Sudoers kuralı silindi."
            else
                warn "Sudoers kuralı silinemedi: $SUDOERS_FILE"
            fi
        else
            log "NOT: Sudoers kuralını silmek için: sudo rm -f $SUDOERS_FILE"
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

ask_sudoers_interactive() {
    echo ""
    echo "[${APP_NAME}] ============================================================"
    echo "[${APP_NAME}] ${APP_NAME} sistem komutlarını sudo ile çalıştırır."
    echo "[${APP_NAME}] Şifre sormadan çalışması için bir kez sudo şifresi gerekir ve"
    echo "[${APP_NAME}] ${SUDOERS_FILE} dosyası oluşturulur."
    echo "[${APP_NAME}] Onaylıyor musunuz?"
    echo "[${APP_NAME}] ============================================================"
    local yn
    read -r -p "[${APP_NAME}] sudoers kuralı eklensin mi? [E/h] " yn
    case "${yn:-e}" in
        e|E|y|Y|"")
            log "sudoers şifresiz kuralı ekleniyor (bir kez şifre istenecek)..."
            if ! add_sudoers_rule; then
                warn "sudoers kuralı eklenemedi (şifre sorulmaya devam eder)."
            fi
            ;;
        *)
            log "sudoers kuralı eklenmedi; her işlemde şifre sorulacak."
            ;;
    esac
}

# ---------------------------------------------------------------------------
# Ana akış
# ---------------------------------------------------------------------------
SYS_PM="$(detect_pm)"

if [ "$LEGACY_ADD_SUDOERS" = 1 ]; then
    add_sudoers_rule
    exit $?
fi

if [ "$CHECK_MISSING" = 1 ]; then
    check_missing
    exit 0
fi

if [ "$DO_UNINSTALL" = 1 ]; then
    uninstall_user_files
    exit 0
fi

if [ "$SYSTEM_ONLY" = 1 ]; then
    if ! install_system_groups "$SYS_PM"; then
        err "Sistem paketleri kurulamadı."
        exit 1
    fi
    if ! verify_python; then
        exit 1
    fi
    if [ "$SUDOERS_MODE" = "yes" ]; then
        if ! add_sudoers_rule; then
            err "sudoers kuralı eklenemedi."
            exit 1
        fi
    fi
    exit 0
fi

# 1) Sistem bağımlılıkları
if [ "$SKIP_SYSTEM" = 0 ]; then
    if [ -n "$SYS_PM" ]; then
        install_system_groups "$SYS_PM" || warn "Sistem paketleri tam olarak kurulamadı."
    else
        warn "Desteklenen paket yöneticisi bulunamadı — sistem paketleri adımı atlandı."
    fi
else
    log "Sistem paketleri adımı atlandı (--skip-system)."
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

# 4) İsteğe bağlı: sudo şifresiz kural (NOPASSWD)
if [ "$SUDOERS_MODE" = "yes" ]; then
    if ! add_sudoers_rule; then
        warn "sudoers kuralı eklenemedi (şifre sorulmaya devam eder)."
    fi
elif [ "$SUDOERS_MODE" = "ask" ]; then
    if [ "$ASSUME_YES" = 1 ]; then
        log "Etkileşimsiz kurulum — sudoers kuralı atlandı (eklemek için: --sudoers)."
    elif [ "${ABREK_NOPASSWD:-1}" != "1" ]; then
        log "ABREK_NOPASSWD=0 — sudoers kuralı istenmedi."
    elif [ -t 0 ]; then
        ask_sudoers_interactive
    else
        log "Etkileşimli terminal yok — sudoers kuralı atlanıyor."
        log "Elle eklemek için: sudo ./install.sh --add-sudoers"
    fi
fi
