"""Steam kütüphane taraması, shader önbelleği ve ortam değişkeni yardımcıları."""
from __future__ import annotations

import contextlib
import os
import re
from collections.abc import Iterable, Sequence
from pathlib import Path

from .models import GameProfile

_LIB_PATH_RE = re.compile(r'^\s*"path"\s+"([^"]+)"\s*$')


# ---------------------------------------------------------------------------
# Steam kütüphaneleri
# ---------------------------------------------------------------------------

def config_home() -> Path:
    return Path(os.environ.get("XDG_CONFIG_HOME") or Path.home() / ".config")


def shader_env_file() -> Path:
    """Shader cache limitlerinin yazıldığı environment.d dosyası."""
    return config_home() / "environment.d" / "abrek-gaming.conf"


def steam_root_candidates() -> list[Path]:
    """Olası Steam kök dizinleri (yerel + Flatpak)."""
    home = Path.home()
    xdg_data = Path(os.environ.get("XDG_DATA_HOME") or home / ".local" / "share")
    return [
        xdg_data / "Steam",
        home / ".steam" / "steam",
        home / ".steam" / "root",
        home / ".var/app/com.valvesoftware.Steam/.local/share/Steam",
        home / ".var/app/com.valvesoftware.Steam/data/Steam",
    ]


def parse_library_folders(vdf_path: Path) -> list[Path]:
    """``libraryfolders.vdf`` içindeki ``"path"`` satırlarını döndürür."""
    paths: list[Path] = []
    try:
        text = vdf_path.read_text(errors="replace")
    except OSError:
        return paths
    for line in text.splitlines():
        m = _LIB_PATH_RE.match(line)
        if not m:
            continue
        p = Path(m.group(1))
        if p not in paths:
            paths.append(p)
    return paths


def steam_libraries(roots: Sequence[Path] | None = None) -> list[Path]:
    """``steamapps`` içeren kütüphane köklerini döndürür.

    ``roots`` verilmezse bilinen Steam kökleri taranır; her kökün
    ``steamapps/libraryfolders.vdf`` dosyasındaki ek kütüphaneler de eklenir.
    """
    if roots is None:
        roots = [r for r in steam_root_candidates() if r.is_dir()]
    libs: list[Path] = []
    for root in roots:
        root = Path(root)
        candidates = [root, *parse_library_folders(root / "steamapps" / "libraryfolders.vdf")]
        for lib in candidates:
            if not (lib / "steamapps").is_dir():
                continue
            if lib not in libs:
                libs.append(lib)
    return libs


def installed_apps(libraries: Iterable[Path] | None = None) -> dict[int, Path]:
    """Kurulu Steam oyunları: ``{appid: kütüphane kökü}``."""
    libs = list(libraries) if libraries is not None else steam_libraries()
    found: dict[int, Path] = {}
    for lib in libs:
        steamapps = Path(lib) / "steamapps"
        if not steamapps.is_dir():
            continue
        for manifest in steamapps.glob("appmanifest_*.acf"):
            m = re.fullmatch(r"appmanifest_(\d+)\.acf", manifest.name)
            if m:
                found.setdefault(int(m.group(1)), Path(lib))
    return found


def is_installed(appid: int, libraries: Iterable[Path] | None = None) -> bool:
    return appid in installed_apps(libraries)


def steam_run_url(appid: int) -> str:
    return f"steam://rungameid/{int(appid)}"


# ---------------------------------------------------------------------------
# Oyun başına shader önbelleği
# ---------------------------------------------------------------------------

def _cache_files_for_library(game: GameProfile, lib: Path) -> list[Path]:
    steamapps = Path(lib) / "steamapps"
    files: list[Path] = []

    base = steamapps / "shadercache" / str(game.steam_appid)
    if base.is_dir():
        for root, _dirs, names in os.walk(base, onerror=lambda _e: None, followlinks=False):
            for name in names:
                files.append(Path(root) / name)

    for rel_dir, pattern in game.cache_extra:
        folder = steamapps / rel_dir.format(appid=game.steam_appid)
        if not folder.is_dir():
            continue
        for p in sorted(folder.rglob(pattern)):
            if p.is_file() or p.is_symlink():
                files.append(p)
    return files


def shader_cache_files(game: GameProfile, libraries: Iterable[Path] | None = None) -> list[Path]:
    """Oyunun silinecek shader önbellek dosyaları (klasörler değil)."""
    libs = list(libraries) if libraries is not None else steam_libraries()
    seen: set[Path] = set()
    out: list[Path] = []
    for lib in libs:
        for f in _cache_files_for_library(game, Path(lib)):
            if f not in seen:
                seen.add(f)
                out.append(f)
    return out


def shader_cache_size(game: GameProfile, libraries: Iterable[Path] | None = None) -> int:
    total = 0
    for f in shader_cache_files(game, libraries):
        with contextlib.suppress(OSError):
            total += f.lstat().st_size
    return total


def clean_shader_cache(
    game: GameProfile, libraries: Iterable[Path] | None = None,
) -> tuple[int, list[str]]:
    """Yalnızca dosyaları siler; klasörlere dokunmaz. ``(freed_bytes, errors)``."""
    freed = 0
    errors: list[str] = []
    for f in shader_cache_files(game, libraries):
        try:
            size = f.lstat().st_size
            f.unlink()
            if not f.exists() and not f.is_symlink():
                freed += size
        except OSError as e:
            errors.append(f"{f.name}: {e}")
    return freed, errors


# ---------------------------------------------------------------------------
# Shader cache ortam değişkeni (environment.d/abrek-gaming.conf)
# ---------------------------------------------------------------------------

def shader_env_lines(gpu_vendor: str) -> list[str]:
    if (gpu_vendor or "").upper() == "NVIDIA":
        return [
            "__GL_SHADER_DISK_CACHE_SIZE=12000000000",
            "__GL_SHADER_DISK_CACHE_SKIP_CLEANUP=1",
        ]
    return ["MESA_SHADER_CACHE_MAX_SIZE=12G"]


def cmd_shader_cache_env(gpu_vendor: str) -> list[str]:
    """``~/.config/environment.d/abrek-gaming.conf`` yazan komut (sudo gerekmez).

    AMD/Intel için MesaLimiti, NVIDIA için GL shader disk cache limiti yazılır.
    Değişiklik bir sonraki oturum açılışında etkin olur.
    """
    lines = [
        "# Abrek Optimizer — oyun shader önbelleği limitleri (yeniden oturum açınca etkin)",
        *shader_env_lines(gpu_vendor),
    ]
    if (gpu_vendor or "").upper() == "NVIDIA":
        lines.append("# SKIP_CLEANUP=1: limit aşımında eski girdilerin silinmesini engeller (stutter azalır)")
    body = "\n".join(lines)
    label = (
        "NVIDIA shader cache limiti (12 GB)"
        if (gpu_vendor or "").upper() == "NVIDIA"
        else "Mesa shader cache limiti (12 GB)"
    )
    script = (
        'dir="${XDG_CONFIG_HOME:-$HOME/.config}/environment.d"\n'
        'mkdir -p "$dir"\n'
        "cat > \"$dir/abrek-gaming.conf\" <<'EOF'\n"
        f"{body}\n"
        "EOF\n"
        f'echo "{label} yazıldı: $dir/abrek-gaming.conf (yeniden oturum açınca etkin)"'
    )
    return ["bash", "-lc", script]


def has_shader_cache_env(gpu_vendor: str) -> bool:
    """Shader cache ortam değişkeni yapılandırılmış mı?"""
    try:
        text = shader_env_file().read_text(errors="replace")
    except OSError:
        return False
    if (gpu_vendor or "").upper() == "NVIDIA":
        return "__GL_SHADER_DISK_CACHE_SIZE=" in text
    return "MESA_SHADER_CACHE_MAX_SIZE=" in text
