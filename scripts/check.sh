#!/usr/bin/env bash
# Abrek Optimizer yerel/CI doğrulama betiği.
# Kullanım: scripts/check.sh   (veya: bash scripts/check.sh)
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

PY="${PYTHON:-}"
if [ -z "$PY" ]; then
    if [ -x "$ROOT_DIR/.venv/bin/python" ]; then
        PY="$ROOT_DIR/.venv/bin/python"
    elif command -v python3 >/dev/null 2>&1; then
        PY="python3"
    elif command -v python >/dev/null 2>&1; then
        PY="python"
    else
        echo "[check] HATA: python bulunamadı" >&2
        exit 1
    fi
fi

RUFF="${RUFF:-}"
if [ -z "$RUFF" ]; then
    if [ -x "$ROOT_DIR/.venv/bin/ruff" ]; then
        RUFF="$ROOT_DIR/.venv/bin/ruff"
    elif command -v ruff >/dev/null 2>&1; then
        RUFF="$(command -v ruff)"
    fi
fi

echo "[check] 1/5 Kabuk sözdizimi"
for script in install.sh install-gui.sh run.sh scripts/check.sh packaging/aur/PKGBUILD; do
    bash -n "$script"
done

echo "[check] 2/5 Sürüm ve paket tutarlılığı"
"$PY" - <<'PY'
from __future__ import annotations

import re
from pathlib import Path

from abrekoptimizer import __version__

root = Path(".")
pkgbuild = (root / "packaging/aur/PKGBUILD").read_text(encoding="utf-8")
m = re.search(r"^pkgver=(.+)$", pkgbuild, re.M)
assert m, "PKGBUILD içinde pkgver yok"
assert m.group(1).strip() == __version__, f"PKGBUILD pkgver {m.group(1)} != {__version__}"
srcinfo = (root / "packaging/aur/.SRCINFO").read_text(encoding="utf-8")
m = re.search(r"^\s*pkgver = (.+)$", srcinfo, re.M)
assert m and m.group(1).strip() == __version__, ".SRCINFO pkgver sürümle uyuşmuyor"
readme = (root / "README.md").read_text(encoding="utf-8")
assert f"Release: [v{__version__}]" in readme, "README sürüm bağlantısı güncel değil"
print(f"[check] sürüm {__version__} tutarlı")
PY

echo "[check] 3/5 Ruff lint"
if [ -z "$RUFF" ]; then
    echo "[check] HATA: ruff bulunamadı (pip install ruff veya .venv/bin/ruff gerekli)" >&2
    exit 1
fi
"$RUFF" check abrekoptimizer/ tests/ installer.py packaging/ scripts/ 2>/dev/null || \
    "$RUFF" check abrekoptimizer/ tests/ installer.py scripts/

echo "[check] 4/5 Python testleri (offscreen Qt)"
QT_QPA_PLATFORM="${QT_QPA_PLATFORM:-offscreen}" "$PY" -m pytest -q tests/

echo "[check] 5/5 CLI duman testi"
EXPECTED_VERSION="$("$PY" -c 'from abrekoptimizer import __version__; print(__version__)')"
"$PY" -m abrekoptimizer --version | grep -Fq "$EXPECTED_VERSION"
"$PY" -m abrekoptimizer --help >/dev/null
[ -x "$ROOT_DIR/abrekoptimizer/privhelper.py" ] || {
    echo "[check] HATA: privhelper.py çalıştırılabilir değil" >&2
    exit 1
}

echo "[check] Tüm kontroller başarılı."
