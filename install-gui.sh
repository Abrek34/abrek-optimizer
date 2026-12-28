#!/usr/bin/env bash
# Abrek Optimizer grafiksel kurulum başlatıcısı.
#
# Çalıştırma:  ./install-gui.sh   (veya dosya yöneticisinden çift tık)
# Eksikleri otomatik kurar: python3 + venv + pip (sudo/pkexec ile) ve
# .venv içine PySide6-Essentials + psutil. Sonra installer.py'yi açar.
set -euo pipefail

APP_NAME="Abrek Optimizer"
PROJECT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$PROJECT_DIR"

log() { echo "[${APP_NAME}] $*"; }

gui_error() {
    local msg="$1"
    echo "[${APP_NAME}] HATA: ${msg}" >&2
    if [ ! -t 2 ]; then
        if command -v kdialog >/dev/null 2>&1; then
            kdialog --title "${APP_NAME} Kurulum" --error "$msg" >/dev/null 2>&1 || true
        elif command -v zenity >/dev/null 2>&1; then
            zenity --error --title="${APP_NAME} Kurulum" --text="$msg" >/dev/null 2>&1 || true
        elif command -v xmessage >/dev/null 2>&1; then
            xmessage -center "$msg" >/dev/null 2>&1 || true
        fi
    fi
    exit 1
}

# Terminal yoksa (dosya yöneticisinden çift tık) kendini bir terminalde yeniden başlat.
relaunch_in_terminal() {
    local term
    for term in konsole kgx gnome-terminal xfce4-terminal mate-terminal lxterminal kitty alacritty foot xterm; do
        command -v "$term" >/dev/null 2>&1 || continue
        case "$term" in
            konsole|xterm|xfce4-terminal|mate-terminal|lxterminal|alacritty)
                exec env ABREK_GUI_TERMINAL=1 "$term" -e bash "$PROJECT_DIR/install-gui.sh" "$@"
                ;;
            gnome-terminal|kgx)
                exec env ABREK_GUI_TERMINAL=1 "$term" -- bash "$PROJECT_DIR/install-gui.sh" "$@"
                ;;
            kitty|foot)
                exec env ABREK_GUI_TERMINAL=1 "$term" bash "$PROJECT_DIR/install-gui.sh" "$@"
                ;;
        esac
    done
    return 1
}

if [ ! -t 1 ] && [ "${ABREK_GUI_TERMINAL:-0}" != "1" ]; then
    relaunch_in_terminal "$@" || true
fi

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

run_root() {
    if [ "$(id -u)" -eq 0 ]; then
        "$@"
    elif [ -t 0 ]; then
        sudo "$@"
    elif command -v pkexec >/dev/null 2>&1; then
        pkexec "$@"
    else
        echo "[${APP_NAME}] HATA: sudo/pkexec bulunamadı." >&2
        return 1
    fi
}

install_python_stack() {
    local pm
    pm="$(detect_pm)"
    if [ -z "$pm" ]; then
        gui_error "Desteklenen paket yöneticisi bulunamadı. Lütfen python3, python3-venv ve pip'i elle kurun."
    fi
    log "Python 3 / venv / pip sistem paketleri kuruluyor (${pm})..."
    case "$pm" in
        pacman)
            if ! compgen -G "/var/lib/pacman/sync/*.db" >/dev/null 2>&1; then
                run_root pacman -Sy --noconfirm || return 1
            fi
            run_root pacman -S --needed --noconfirm python python-pip
            ;;
        apt-get)
            run_root apt-get update -qq || true
            run_root env DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
                python3 python3-venv python3-pip
            ;;
        dnf)
            run_root dnf install -y python3 python3-pip
            ;;
        zypper)
            run_root zypper --non-interactive install python3 python3-pip python3-venv \
                || run_root zypper --non-interactive install python3 python3-pip
            ;;
    esac
}

venv_healthy() {
    [ -f .venv/pyvenv.cfg ] \
        && [ -x .venv/bin/python ] \
        && .venv/bin/python -c "import sys" >/dev/null 2>&1 \
        && .venv/bin/python -m pip --version >/dev/null 2>&1
}

deps_healthy() {
    venv_healthy && .venv/bin/python -c "import PySide6, psutil" >/dev/null 2>&1
}

# 1) Python 3 + venv modülü
if ! command -v python3 >/dev/null 2>&1; then
    log "python3 bulunamadı — sistem paketleri kuruluyor..."
    install_python_stack || gui_error "python3 kurulamadı. Lütfen elle kurun (pacman -S python / apt install python3)."
fi
if ! python3 -c "import venv, ensurepip" >/dev/null 2>&1; then
    log "python3 venv/ensurepip modülü eksik — sistem paketleri kuruluyor..."
    install_python_stack || true
fi
if ! python3 -c "import venv, ensurepip" >/dev/null 2>&1; then
    gui_error "python3 'venv' modülü bulunamadı. Debian/Ubuntu: sudo apt install python3-venv"
fi
if [ ! -r requirements.txt ]; then
    gui_error "requirements.txt bulunamadı: ${PROJECT_DIR}"
fi

# 2) Proje sanal ortamı + PySide6/psutil (installer.py için)
if ! deps_healthy; then
    if [ -d .venv ] && ! venv_healthy; then
        log "Bozuk .venv yeniden oluşturuluyor..."
        rm -rf .venv
    fi
    if [ ! -d .venv ]; then
        log "Sanal ortam oluşturuluyor (.venv)..."
        rm -rf .venv
        if ! python3 -m venv .venv; then
            log "venv oluşturulamadı — sistem paketleri kurulup yeniden denenecek..."
            install_python_stack || true
            rm -rf .venv
            if ! python3 -m venv .venv; then
                gui_error "Sanal ortam oluşturulamadı (python3 -m venv .venv)."
            fi
        fi
    fi
    log "Python bağımlılıkları kuruluyor (PySide6-Essentials, psutil) — ilk kurulumda birkaç dakika sürebilir..."
    if ! .venv/bin/python -m pip install --disable-pip-version-check -r requirements.txt; then
        gui_error "Bağımlılıklar kurulamadı (pip install -r requirements.txt). İnternet bağlantınızı kontrol edin."
    fi
    cp requirements.txt .venv/.requirements.stamp
fi

if ! deps_healthy; then
    gui_error "PySide6/psutil .venv içinde yüklenemedi."
fi

exec .venv/bin/python installer.py "$@"
