#!/usr/bin/env bash
# Abrek Optimizer (Rust) grafiksel kurulum başlatıcısı.
#
# Çalıştırma:  ./install-gui.sh   (veya dosya yöneticisinden çift tık)
# Gerekirse kendini bir terminalde yeniden başlatır ve install.sh --user çalıştırır.
set -euo pipefail

APP_NAME="Abrek Optimizer"
PROJECT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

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

if ! "$PROJECT_DIR/install.sh" --user "$@"; then
    gui_error "Kurulum tamamlanamadı. Ayrıntılar için terminal çıktısına bakın."
fi

echo
echo "[${APP_NAME}] Kurulum tamamlandı. Uygulamayı menüden veya 'abrek-optimizer' komutuyla başlatabilirsiniz."
if [ -t 0 ] && [ "${ABREK_GUI_TERMINAL:-0}" = "1" ]; then
    read -r -p "Kapatmak için Enter'a basın..." _ || true
fi
