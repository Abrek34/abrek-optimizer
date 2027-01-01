#!/usr/bin/env bash
# Abrek Optimizer (Rust) çalıştırma betiği.
set -euo pipefail

APP_NAME="Abrek Optimizer"
APP_BIN="abrek-optimizer"
DIR="$(cd "$(dirname "$0")" && pwd)"
export PATH="$HOME/.cargo/bin:$PATH"

# 1) Dağıtım paketindeki hazır ikili (kaynak ağacı değilse)
if [ -x "$DIR/$APP_BIN" ] && [ ! -f "$DIR/Cargo.toml" ]; then
    exec "$DIR/$APP_BIN" "$@"
fi

# 2) Kaynak ağacı: cargo ile release çalıştır
if [ -f "$DIR/Cargo.toml" ] && command -v cargo >/dev/null 2>&1; then
    cd "$DIR"
    exec cargo run --release -- "$@"
fi

# 3) Kurulu komut
if command -v "$APP_BIN" >/dev/null 2>&1; then
    exec "$APP_BIN" "$@"
fi

echo "[${APP_NAME}] HATA: '$APP_BIN' ikilisi veya cargo bulunamadı." >&2
echo "  Kurulum: ./install.sh   (Rust toolchain: https://rustup.rs)" >&2
exit 1
