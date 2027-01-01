#!/usr/bin/env bash
# Abrek Optimizer (Rust) yerel/CI doğrulama betiği.
# Kullanım: scripts/check.sh   (veya: bash scripts/check.sh)
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"
export PATH="$HOME/.cargo/bin:$PATH"

echo "[check] 1/5 Kabuk sözdizimi"
for script in install.sh install-gui.sh run.sh scripts/check.sh; do
    bash -n "$script"
done

echo "[check] 2/5 Biçim (cargo fmt --check)"
cargo fmt --all -- --check

echo "[check] 3/5 Clippy (-D warnings)"
cargo clippy --locked --all-targets -- -D warnings

echo "[check] 4/5 Testler"
cargo test --locked --all-targets

echo "[check] 5/5 CLI duman testi"
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)"
cargo build --quiet --locked
BIN="$ROOT_DIR/target/debug/abrek-optimizer"
OYUNMODU="$ROOT_DIR/target/debug/oyunmodu"
"$BIN" --version | grep -Fq "$VERSION"
"$BIN" --help | grep -Fq -- "--game"
"$BIN" --doctor --json >/dev/null || true
"$OYUNMODU" --version | grep -Fq "$VERSION"
"$OYUNMODU" --help | grep -Fq -- "kesif"
"$OYUNMODU" --help | grep -Fq -- "kiyasla"
"$OYUNMODU" kesif --json | grep -Fq '"stage": 0'
SMOKE_DIR="$(mktemp -d)"
trap 'rm -rf "$SMOKE_DIR"' EXIT
printf 'fps,frametime,elapsed\n100,10.0,0.0\n50,20.0,0.1\n' >"$SMOKE_DIR/log.csv"
"$OYUNMODU" analiz "$SMOKE_DIR/log.csv" --json | grep -Fq '"samples": 2'
[ -x "$ROOT_DIR/assets/privhelper.py" ] || {
    echo "[check] HATA: assets/privhelper.py çalıştırılabilir değil" >&2
    exit 1
}

echo "[check] Tüm kontroller başarılı."
