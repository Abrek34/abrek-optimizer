#!/usr/bin/env bash
# Abrek Optimizer (Rust) yerel/CI doğrulama betiği.
# Kullanım: scripts/check.sh   (veya: bash scripts/check.sh)
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"
export PATH="$HOME/.cargo/bin:$PATH"
export PYTHONDONTWRITEBYTECODE=1

echo "[check] 1/6 Kabuk sözdizimi"
for script in install.sh install-gui.sh run.sh scripts/check.sh; do
    bash -n "$script"
done

echo "[check] 2/6 Biçim (cargo fmt --check)"
cargo fmt --all -- --check

echo "[check] 3/6 Clippy (-D warnings)"
cargo clippy --locked --all-targets -- -D warnings

echo "[check] 4/6 Testler"
cargo test --locked --all-targets

echo "[check] 5/6 Ayrıcalıklı yardımcı (privhelper.py) testleri"
[ -x "$ROOT_DIR/assets/privhelper.py" ] || {
    echo "[check] HATA: assets/privhelper.py çalıştırılabilir değil" >&2
    exit 1
}
python3 tests/test_privhelper.py

echo "[check] 6/6 CLI duman testi"
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)"
cargo build --quiet --locked
BIN="$ROOT_DIR/target/debug/abrek-optimizer"
OYUNMODU="$ROOT_DIR/target/debug/oyunmodu"
SMOKE_DIR="$(mktemp -d)"
trap 'rm -rf "$SMOKE_DIR"' EXIT
export ABREK_STATE_DIR="$SMOKE_DIR/state"

"$BIN" --version | grep -Fq "$VERSION"
"$BIN" --help | grep -Fq -- "--game"
# Gizli süreç dışı gözetmen kipi geçersiz PID ile yan etkisiz 2 döndürür.
set +e
"$BIN" --session-watchdog 0 >/dev/null 2>&1
WD_RC=$?
set -e
[ "$WD_RC" -eq 2 ] || {
    echo "[check] HATA: --session-watchdog 0 çıkış kodu $WD_RC (beklenen 2)" >&2
    exit 1
}
"$BIN" --doctor --json >/dev/null || true
"$OYUNMODU" --version | grep -Fq "$VERSION"
for needle in kesif kiyasla oturum geri-al olc run irq; do
    "$OYUNMODU" --help | grep -Fq -- "$needle"
done
"$OYUNMODU" kesif --json | grep -Fq '"stage": 0'

# 1. aşama: tek CSV analizi (salt okunur)
printf 'fps,frametime,elapsed\n100,10.0,0.0\n50,20.0,0.1\n' >"$SMOKE_DIR/log.csv"
"$OYUNMODU" analiz "$SMOKE_DIR/log.csv" --json | grep -Fq '"samples": 2'

# 2. aşama: boş durum dizini oturum listesi (salt okunur)
"$OYUNMODU" oturum listele --json | grep -Fq '[]'

# 4. aşama: kısa salt okunur gözlem ve arşivleme
"$OYUNMODU" olc --json --sure 0.2 --aralik-ms 50 | grep -Fq '"stage": 4'
"$OYUNMODU" olc --json --sure 0.2 --aralik-ms 50 --kaydet >"$SMOKE_DIR/olc.json"
grep -Fq '"archive_path"' "$SMOKE_DIR/olc.json"
ls "$SMOKE_DIR/state/oyunmodu/monitor"/*.json >/dev/null

# 5. aşama: izolasyon planı (komut çalıştırılmaz, systemd gerekmez)
"$OYUNMODU" run --plan --json -- /bin/true | grep -Fq '"stage": 5'

# 6. aşama: IRQ planı (salt okunur; ilk çevrimiçi CPU hedeflenir)
FIRST_CPU="$(cut -d, -f1 /sys/devices/system/cpu/online | cut -d- -f1)"
"$OYUNMODU" irq planla --cpular "$FIRST_CPU" --json | grep -Fq '"target_list"'

echo "[check] Tüm kontroller başarılı."
