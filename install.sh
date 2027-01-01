#!/usr/bin/env bash
# Abrek Optimizer (Rust) — kurulum / kaldırma betiği (CLI + GUI ortak).
#
#   ./install.sh                  # kullanıcı kurulumu (~/.local) + ayrıcalıklı yardımcı
#   ./install.sh --system         # /usr/local altına sistem kurulumu (sudo/root)
#   ./install.sh --gaming-tools   # oyun araçlarını da kur (gamemode, mangohud, gamescope, ...)
#   ./install.sh --yes            # etkileşimsiz kurulum
#   ./install.sh --system-only    # sistem paketleri + ayrıcalıklı yardımcı (sudo/root)
#   ./install.sh --skip-system    # sistem adımını atla (yalnız kullanıcı dosyaları)
#   ./install.sh --install-helper # yalnız ayrıcalıklı yardımcıyı kur (pkexec)
#   ./install.sh --remove-helper  # yalnız ayrıcalıklı yardımcıyı ve eski sudoers kuralını kaldır
#   ./install.sh --skip-helper    # ayrıcalıklı yardımcıyı (privhelper) kurma
#   ./install.sh --check-missing  # eksik paketleri + yardımcı durumunu makine okunur listele
#   ./install.sh --uninstall      # kullanıcı kurulumunu kaldır
#
# Ayrıcalıklı işlemler NOPASSWD sudoers yerine pkexec ile çalışan root sahipli
# /usr/local/lib/abrek-optimizer/privhelper.py yardımcısı üzerinden yürütülür.
set -euo pipefail

APP_ID="abrekoptimizer"
APP_NAME="Abrek Optimizer"
BIN_NAME="abrek-optimizer"
OYUNMODU_BIN="oyunmodu"
PROJECT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
HELPER_SOURCE="$PROJECT_DIR/assets/privhelper.py"
HELPER_DIR="/usr/local/lib/abrek-optimizer"
HELPER_FILE="$HELPER_DIR/privhelper.py"
LEGACY_SUDOERS="/etc/sudoers.d/90-abrek-optimizer"

MODE="user"
PREFIX="${PREFIX:-}"
ASSUME_YES=0
SKIP_SYSTEM=0
SYSTEM_ONLY=0
WITH_GAMING=0
SKIP_HELPER=0
DO_INSTALL_HELPER=0
DO_REMOVE_HELPER=0
DO_UNINSTALL=0
CHECK_MISSING=0
SHOW_HELP=0

usage() {
    cat <<EOF
${APP_NAME} (Rust) kurulum betiği

Kullanım: ./install.sh [seçenekler]

  --user                 Kullanıcı kurulumu: ~/.local (varsayılan)
  --system               Sistem kurulumu: /usr/local (sudo/root gerekir)
  --prefix DİZİN         Kurulum önekini değiştir (varsayılan: ~/.local veya /usr/local)
  -y, --yes              Etkileşimsiz kurulum (parolasız sudo yoksa sistem adımı atlanır)
      --gaming-tools     Oyun araçlarını da kur: gamemode, mangohud, gamescope,
                         scx-scheds, cachyos-settings, proton-cachyos, ananicy-cpp...
      --skip-system      Sistem adımını atla (paketler + yardımcı)
      --system-only      Derleme bağımlılıklarını ve ayrıcalıklı yardımcıyı kur (sudo/root)
      --skip-helper      Ayrıcalıklı yardımcıyı (privhelper) kurma
      --install-helper   Yalnız ayrıcalıklı yardımcıyı kur ve çık (sudo/root)
      --remove-helper    Yalnız ayrıcalıklı yardımcıyı ve eski sudoers kuralını kaldır
      --check-missing    Eksik paketleri + yardımcı durumunu makine okunur listele
      --uninstall        Kurulumu kaldır (komutlar, menü girdisi, ikon)
  -h, --help             Bu yardımı göster

Kaynak ağacından çalıştırıldığında release derlemesi (cargo build --release)
yapılır; yanında hazır '${BIN_NAME}' ve '${OYUNMODU_BIN}' ikilileri bulunan
dağıtım paketinde (Cargo.toml yoksa) derleme yapılmadan hazır ikililer kurulur.
Kurulum her iki komutu da içerir: ${BIN_NAME} (GUI/CLI) ve ${OYUNMODU_BIN}
(ölçüm tabanlı oyun performansı CLI'si; örn. '${OYUNMODU_BIN} kesif').

Ayrıcalıklı işlemler NOPASSWD sudoers yerine pkexec ile çalışan root sahipli
${HELPER_FILE} yardımcısı üzerinden yürütülür.
EOF
}

log()  { echo "[${APP_NAME}] $*"; }
warn() { echo "[${APP_NAME}] UYARI: $*" >&2; }
err()  { echo "[${APP_NAME}] HATA: $*" >&2; }

while [ $# -gt 0 ]; do
    case "$1" in
        --user)             MODE="user" ;;
        --system)           MODE="system" ;;
        --prefix)
            shift
            if [ $# -eq 0 ]; then
                err "--prefix için bir dizin gerekli"
                exit 2
            fi
            PREFIX="$1"
            ;;
        --prefix=*)         PREFIX="${1#*=}" ;;
        -y|--yes)           ASSUME_YES=1 ;;
        --skip-system)      SKIP_SYSTEM=1 ;;
        --system-only)      SYSTEM_ONLY=1 ;;
        --gaming-tools)     WITH_GAMING=1 ;;
        --skip-helper)      SKIP_HELPER=1 ;;
        --install-helper)   DO_INSTALL_HELPER=1 ;;
        --remove-helper)    DO_REMOVE_HELPER=1 ;;
        --check-missing)    CHECK_MISSING=1 ;;
        --uninstall)        DO_UNINSTALL=1 ;;
        -h|--help)          SHOW_HELP=1 ;;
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
    if [ "$ASSUME_YES" = 1 ] && [ ! -t 0 ] && ! sudo -n true 2>/dev/null; then
        warn "Parolasız sudo yok; etkileşimsiz kurulumda sistem adımı atlanıyor: $*"
        return 1
    fi
    sudo "$@"
}

load_packages() {
    local pm="$1"
    BUILD_PKGS=()
    GAMING_PKGS=()
    case "$pm" in
        pacman)
            BUILD_PKGS=(
                base-devel pkgconf clang cmake make git curl
                libxkbcommon libxkbcommon-x11 libxcb xcb-util-wm xcb-util-image xcb-util-keysyms
                wayland wayland-protocols mesa fontconfig freetype2 openssl
            )
            GAMING_PKGS=(
                gamemode lib32-gamemode mangohud lib32-mangohud gamescope scx-scheds
                cachyos-settings proton-cachyos ananicy-cpp irqbalance
            )
            ;;
        apt-get)
            BUILD_PKGS=(
                build-essential pkg-config clang cmake make git curl
                libxkbcommon-dev libxkbcommon-x11-dev libxcb1-dev libxcb-render0-dev
                libxcb-shape0-dev libxcb-xfixes0-dev libwayland-dev wayland-protocols
                libgl1-mesa-dev libfontconfig1-dev libfreetype6-dev libssl-dev
            )
            GAMING_PKGS=(gamemode mangohud gamescope)
            ;;
        dnf)
            BUILD_PKGS=(
                gcc gcc-c++ clang cmake make git curl pkgconf-pkg-config
                libxkbcommon-devel libxkbcommon-x11-devel libxcb-devel
                wayland-devel wayland-protocols-devel mesa-libGL-devel
                fontconfig-devel freetype-devel openssl-devel
            )
            GAMING_PKGS=(gamemode mangohud gamescope)
            ;;
        zypper)
            BUILD_PKGS=(
                gcc gcc-c++ clang cmake make git curl pkg-config
                libxkbcommon-devel libxkbcommon-x11-devel libxcb-devel
                wayland-devel wayland-protocols-devel Mesa-libGL-devel
                fontconfig-devel freetype2-devel libopenssl-devel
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

install_system_groups() {
    local pm="$1"
    if [ -z "$pm" ]; then
        warn "Desteklenen paket yöneticisi bulunamadı (apt-get/dnf/pacman/zypper)."
        return 1
    fi
    load_packages "$pm"
    local any_missing=0 p
    for p in "${BUILD_PKGS[@]}"; do
        if ! pm_is_installed "$pm" "$p"; then
            any_missing=1
            break
        fi
    done
    if [ "$WITH_GAMING" = 1 ]; then
        for p in "${GAMING_PKGS[@]}"; do
            if ! pm_is_installed "$pm" "$p"; then
                any_missing=1
                break
            fi
        done
    fi
    if [ "$any_missing" = 1 ]; then
        prepare_pm_lists "$pm"
    fi
    install_group "$pm" "Rust derleme bağımlılıkları" "${BUILD_PKGS[@]}"
    if [ "$WITH_GAMING" = 1 ]; then
        install_group "$pm" "Oyun araçları" "${GAMING_PKGS[@]}"
    fi
    return 0
}

have_build_tools() {
    command -v cargo >/dev/null 2>&1 \
        && command -v cc >/dev/null 2>&1 \
        && command -v pkg-config >/dev/null 2>&1
}

# ---------------------------------------------------------------------------
# Ayrıcalıklı yardımcı (privhelper)
# ---------------------------------------------------------------------------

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
    if [ ! -x /usr/bin/python3 ] && ! command -v python3 >/dev/null 2>&1; then
        warn "python3 bulunamadı; yardımcı çalışmak için /usr/bin/python3 gerekir."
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
#   helper 0|1
#   python3 0|1
#   cargo 0|1
#   missing <build|gaming> <paket>
# ---------------------------------------------------------------------------
check_missing() {
    local pm distro filter_avail=0 p
    pm="$(detect_pm)"
    distro="$(distro_name)"
    echo "pm ${pm}"
    echo "distro ${distro}"
    if helper_trusted "$HELPER_FILE"; then
        echo "helper 1"
    else
        echo "helper 0"
    fi
    if command -v python3 >/dev/null 2>&1; then
        echo "python3 1"
    else
        echo "python3 0"
    fi
    if command -v cargo >/dev/null 2>&1; then
        echo "cargo 1"
    else
        echo "cargo 0"
    fi
    if [ -z "$pm" ]; then
        return 0
    fi
    load_packages "$pm"
    case "$pm" in
        pacman)
            if pacman -Si base-devel >/dev/null 2>&1; then
                filter_avail=1
            fi
            ;;
        apt-get)
            if apt-cache show build-essential >/dev/null 2>&1; then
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

    if [ -f "$PROJECT_DIR/Cargo.toml" ]; then
        _emit_missing build "${BUILD_PKGS[@]}"
    fi
    _emit_missing gaming "${GAMING_PKGS[@]}"
}

# ---------------------------------------------------------------------------
# Derleme ve dosya kurulumu
# ---------------------------------------------------------------------------

is_prebuilt() {
    [ -x "$PROJECT_DIR/$BIN_NAME" ] && [ -x "$PROJECT_DIR/$OYUNMODU_BIN" ] && [ ! -f "$PROJECT_DIR/Cargo.toml" ]
}

ensure_cargo() {
    export PATH="$HOME/.cargo/bin:$PATH"
    if command -v cargo >/dev/null 2>&1; then
        return 0
    fi
    log "Rust toolchain bulunamadı, kuruluyor..."
    if command -v rustup >/dev/null 2>&1; then
        rustup default stable || true
    elif command -v curl >/dev/null 2>&1; then
        curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs \
            | sh -s -- -y --default-toolchain stable || true
    fi
    export PATH="$HOME/.cargo/bin:$PATH"
    if command -v cargo >/dev/null 2>&1; then
        log "Rust hazır: $(rustc --version)"
        return 0
    fi
    err "cargo bulunamadı. Rust'u manuel kurun: https://rustup.rs"
    return 1
}

BIN_SRC=""
OYUNMODU_SRC=""
resolve_binary() {
    if is_prebuilt; then
        BIN_SRC="$PROJECT_DIR/$BIN_NAME"
        OYUNMODU_SRC="$PROJECT_DIR/$OYUNMODU_BIN"
        log "Hazır ikililer kullanılıyor: $BIN_SRC, $OYUNMODU_SRC"
        return 0
    fi
    if [ ! -f "$PROJECT_DIR/Cargo.toml" ]; then
        err "Ne Cargo.toml ne de hazır '$BIN_NAME'/'$OYUNMODU_BIN' ikilileri bulundu: $PROJECT_DIR"
        return 1
    fi
    ensure_cargo || return 1
    log "Release derleniyor (cargo build --release)..."
    if ! (cd "$PROJECT_DIR" && cargo build --release); then
        err "Derleme başarısız oldu."
        return 1
    fi
    BIN_SRC="$PROJECT_DIR/target/release/$BIN_NAME"
    OYUNMODU_SRC="$PROJECT_DIR/target/release/$OYUNMODU_BIN"
    if [ ! -x "$BIN_SRC" ]; then
        err "Derleme çıktısı bulunamadı: $BIN_SRC"
        return 1
    fi
    if [ ! -x "$OYUNMODU_SRC" ]; then
        err "Derleme çıktısı bulunamadı: $OYUNMODU_SRC"
        return 1
    fi
}

write_desktop_entry() {
    local bin_path="$1"
    cat <<DESK
[Desktop Entry]
Type=Application
Name=${APP_NAME}
Comment=Linux sistem temizleme ve oyun performansı aracı
Exec=${bin_path}
TryExec=${bin_path}
Icon=${APP_ID}
Terminal=false
Categories=System;Utility;
Keywords=cleaner;optimizer;gaming;performance;
StartupWMClass=${BIN_NAME}
DESK
}

update_user_caches() {
    local app_dir="$1" icon_theme_dir="$2"
    if command -v update-desktop-database >/dev/null 2>&1; then
        update-desktop-database "$app_dir" >/dev/null 2>&1 || true
    fi
    if command -v gtk-update-icon-cache >/dev/null 2>&1; then
        gtk-update-icon-cache -f -t "$icon_theme_dir" >/dev/null 2>&1 || true
    fi
}

prefix_default() {
    if [ -n "$PREFIX" ]; then
        echo "$PREFIX"
    elif [ "$MODE" = "system" ]; then
        echo "/usr/local"
    else
        echo "$HOME/.local"
    fi
}

install_user_files() {
    local prefix bin_dir data_dir app_dir icon_dir bin_path oyunmodu_path
    prefix="$(prefix_default)"
    bin_dir="$prefix/bin"
    data_dir="${XDG_DATA_HOME:-$HOME/.local/share}"
    app_dir="$data_dir/applications"
    icon_dir="$data_dir/icons/hicolor/scalable/apps"
    bin_path="$bin_dir/$BIN_NAME"
    oyunmodu_path="$bin_dir/$OYUNMODU_BIN"

    mkdir -p "$bin_dir" "$app_dir" "$icon_dir"
    install -Dm755 "$BIN_SRC" "$bin_path"
    install -Dm755 "$OYUNMODU_SRC" "$oyunmodu_path"
    log "Komut kuruldu: $bin_path"
    log "Komut kuruldu: $oyunmodu_path"

    write_desktop_entry "$bin_path" > "$app_dir/AbrekOptimizer.desktop"
    chmod 0644 "$app_dir/AbrekOptimizer.desktop"
    log "Menü girdisi kuruldu: $app_dir/AbrekOptimizer.desktop"

    if [ -f "$PROJECT_DIR/assets/abrek-optimizer.svg" ]; then
        install -Dm644 "$PROJECT_DIR/assets/abrek-optimizer.svg" "$icon_dir/$APP_ID.svg"
        log "İkon kuruldu: $icon_dir/$APP_ID.svg"
    else
        warn "İkon bulunamadı: $PROJECT_DIR/assets/abrek-optimizer.svg"
    fi

    update_user_caches "$app_dir" "$data_dir/icons/hicolor"

    case ":$PATH:" in
        *":$bin_dir:"*) ;;
        *)
            log "NOT: '$bin_dir' PATH'te değil. Şunu ekleyin:"
            log "    export PATH=\"$bin_dir:\$PATH\""
            ;;
    esac
}

install_system_files() {
    local prefix bin_dir share_dir app_dir icon_dir bin_path oyunmodu_path tmp
    prefix="$(prefix_default)"
    bin_dir="$prefix/bin"
    share_dir="$prefix/share"
    app_dir="$share_dir/applications"
    icon_dir="$share_dir/icons/hicolor/scalable/apps"
    bin_path="$bin_dir/$BIN_NAME"
    oyunmodu_path="$bin_dir/$OYUNMODU_BIN"

    if ! pm_run install -d -m 0755 "$bin_dir" "$app_dir" "$icon_dir"; then
        err "Sistem dizinleri oluşturulamadı."
        return 1
    fi
    if ! pm_run install -m 0755 -o root -g root "$BIN_SRC" "$bin_path"; then
        err "İkili kurulamadı: $bin_path"
        return 1
    fi
    log "Komut kuruldu: $bin_path"
    if ! pm_run install -m 0755 -o root -g root "$OYUNMODU_SRC" "$oyunmodu_path"; then
        err "İkili kurulamadı: $oyunmodu_path"
        return 1
    fi
    log "Komut kuruldu: $oyunmodu_path"

    tmp="$(mktemp)"
    write_desktop_entry "$bin_path" > "$tmp"
    if ! pm_run install -Dm644 -o root -g root "$tmp" "$app_dir/AbrekOptimizer.desktop"; then
        rm -f "$tmp"
        err "Menü girdisi kurulamadı: $app_dir/AbrekOptimizer.desktop"
        return 1
    fi
    rm -f "$tmp"
    log "Menü girdisi kuruldu: $app_dir/AbrekOptimizer.desktop"

    if [ -f "$PROJECT_DIR/assets/abrek-optimizer.svg" ]; then
        if ! pm_run install -Dm644 -o root -g root \
            "$PROJECT_DIR/assets/abrek-optimizer.svg" "$icon_dir/$APP_ID.svg"; then
            warn "İkon kurulamadı: $icon_dir/$APP_ID.svg"
        else
            log "İkon kuruldu: $icon_dir/$APP_ID.svg"
        fi
    else
        warn "İkon bulunamadı: $PROJECT_DIR/assets/abrek-optimizer.svg"
    fi

    if command -v update-desktop-database >/dev/null 2>&1; then
        pm_run update-desktop-database "$app_dir" >/dev/null 2>&1 || true
    fi
    if command -v gtk-update-icon-cache >/dev/null 2>&1; then
        pm_run gtk-update-icon-cache -f -t "$share_dir/icons/hicolor" >/dev/null 2>&1 || true
    fi
}

uninstall_files() {
    local prefix data_dir app_dir icon_dir
    if [ "$MODE" = "system" ]; then
        prefix="$(prefix_default)"
        data_dir="$prefix/share"
        app_dir="$data_dir/applications"
        icon_dir="$data_dir/icons/hicolor/scalable/apps"
        pm_run rm -f \
            "$prefix/bin/$BIN_NAME" \
            "$prefix/bin/$OYUNMODU_BIN" \
            "$app_dir/AbrekOptimizer.desktop" \
            "$app_dir/abrekoptimizer.desktop" \
            "$icon_dir/$APP_ID.svg" || warn "Bazı sistem dosyaları kaldırılamadı."
        if [ "$(id -u)" -eq 0 ]; then
            remove_helper || warn "Ayrıcalıklı yardımcı tamamen kaldırılamadı."
        elif [ -e "$HELPER_FILE" ] || [ -f "$LEGACY_SUDOERS" ]; then
            warn "Sistem yardımcısı/eski sudoers hâlâ kurulu. Kaldırmak için: sudo $0 --remove-helper"
        fi
    else
        prefix="$(prefix_default)"
        data_dir="${XDG_DATA_HOME:-$HOME/.local/share}"
        app_dir="$data_dir/applications"
        icon_dir="$data_dir/icons/hicolor/scalable/apps"
        rm -f \
            "$prefix/bin/$BIN_NAME" \
            "$prefix/bin/$OYUNMODU_BIN" \
            "$app_dir/AbrekOptimizer.desktop" \
            "$app_dir/abrekoptimizer.desktop" \
            "$icon_dir/$APP_ID.svg"
        update_user_caches "$app_dir" "$data_dir/icons/hicolor"
        if [ "$(id -u)" -eq 0 ]; then
            remove_helper || warn "Ayrıcalıklı yardımcı tamamen kaldırılamadı."
        elif [ -e "$HELPER_FILE" ] || [ -f "$LEGACY_SUDOERS" ]; then
            warn "Sistem yardımcısı/eski sudoers hâlâ kurulu. Kaldırmak için: sudo $0 --remove-helper"
        fi
    fi
    log "Kaldırma tamam. Proje klasörü ve ayarlar korunuyor: $PROJECT_DIR"
}

# ---------------------------------------------------------------------------
# Ana akış
# ---------------------------------------------------------------------------
SYS_PM="$(detect_pm)"
export PATH="$HOME/.cargo/bin:$PATH"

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
    uninstall_files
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
    if ! command -v python3 >/dev/null 2>&1; then
        warn "python3 bulunamadı; ayrıcalıklı yardımcı /usr/bin/python3 gerektirir."
    fi
    exit 0
fi

NEED_BUILD=0
if ! is_prebuilt; then
    NEED_BUILD=1
fi

if [ "$SKIP_SYSTEM" = 0 ]; then
    if [ "$NEED_BUILD" = 1 ] && ! have_build_tools; then
        if [ -n "$SYS_PM" ]; then
            install_system_groups "$SYS_PM" || warn "Sistem paketleri tam olarak kurulamadı."
        else
            warn "Desteklenen paket yöneticisi bulunamadı — sistem paketleri adımı atlandı."
        fi
    elif [ "$WITH_GAMING" = 1 ]; then
        if [ -n "$SYS_PM" ]; then
            load_packages "$SYS_PM"
            prepare_pm_lists "$SYS_PM"
            install_group "$SYS_PM" "Oyun araçları" "${GAMING_PKGS[@]}"
        else
            warn "Desteklenen paket yöneticisi bulunamadı — oyun araçları kurulamadı."
        fi
    elif [ "$NEED_BUILD" = 1 ]; then
        log "Temel derleme araçları mevcut, paket kurulumu atlanıyor."
    else
        log "Hazır ikili kullanılıyor, derleme bağımlılığı kurulumu atlanıyor."
    fi

    if [ "$SKIP_HELPER" = 0 ]; then
        log "Ayrıcalıklı yardımcı kuruluyor (sudo şifresi gerekebilir)..."
        if ! install_helper; then
            warn "Ayrıcalıklı yardımcı kurulamadı — paket kaldırma/sysctl gibi işlemler için: sudo $0 --install-helper"
        fi
    else
        log "Ayrıcalıklı yardımcı kurulumu atlandı (--skip-helper)."
    fi
else
    log "Sistem adımı atlandı (--skip-system)."
fi

resolve_binary || exit 1

if [ "$MODE" = "system" ]; then
    install_system_files || exit 1
else
    install_user_files
fi
log "Kurulum tamam. Çalıştır: $BIN_NAME  (veya ./run.sh) · oyunmodu için: $OYUNMODU_BIN kesif"
