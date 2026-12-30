"""Sistem durumu tespiti (read-only)."""
from __future__ import annotations

import contextlib
import os
import re
import shutil
import subprocess
import time
from collections.abc import Callable
from pathlib import Path
from typing import Any

from ._helpers import _C_ENV, _read, _run, has, pkg_installed
from .models import Status

# pahalı sorgular (paketler, lspci, systemctl, kwinrc) için kısa TTL'li önbellek.
# ``clear_status_cache()`` uygulama sonrası / elle yenilemede çağrılır.
_CACHE: dict[str, tuple[float, Any]] = {}
_CACHE_TTL_STATIC = 120.0
_CACHE_TTL_SERVICE = 5.0


def clear_status_cache() -> None:
    """Durum tespiti önbelleğini temizler (işlem sonrası taze okuma için)."""
    _CACHE.clear()


def _cached(key: str, ttl: float, fn: Callable[[], Any]) -> Any:
    now = time.monotonic()
    hit = _CACHE.get(key)
    if hit is not None and hit[0] > now:
        return hit[1]
    val = fn()
    _CACHE[key] = (now + ttl, val)
    return val


def _has_cached(name: str) -> bool:
    return bool(_cached(f"bin:{name}", _CACHE_TTL_STATIC, lambda: has(name)))


def _pkg_cached(name: str) -> bool:
    return bool(_cached(f"pkg:{name}", _CACHE_TTL_STATIC, lambda: pkg_installed(name)))


def _ppd_profiles_cached() -> set[str]:
    from ._helpers import ppd_available_profiles
    return _cached("ppd_profiles", _CACHE_TTL_STATIC, ppd_available_profiles)


def _detect_cpu() -> tuple[str, str, str]:
    vendor = model = driver = ""
    try:
        txt = Path("/proc/cpuinfo").read_text()
        for line in txt.splitlines():
            if line.startswith("vendor_id") and not vendor:
                vendor = line.split(":", 1)[1].strip()
            elif line.startswith("model name") and not model:
                model = line.split(":", 1)[1].strip()
            if vendor and model:
                break
    except OSError:
        pass
    driver = _read("/sys/devices/system/cpu/cpu0/cpufreq/scaling_driver")
    return vendor, model, driver


def _detect_gpu() -> tuple[str, str]:
    return _cached("gpu", _CACHE_TTL_STATIC, _detect_gpu_uncached)


def _detect_gpu_uncached() -> tuple[str, str]:
    """Birincil ekran GPU'sunu döner (marka, model).

    ``lspci -mm`` satırı: ``slot "Sınıf" "Üretici" "Aygıt" ...``. Hibrit
    sistemlerde Intel/AMD iGPU ``VGA compatible controller``, ayrık GPU ise
    ``3D controller`` / ``Display controller`` olarak görünür. Öncelik sırası
    VGA > 3D > Display'dir; böylece ikincil ve çoğu zaman askıdaki ayrık kart
    birincil GPU sanılmaz.
    """
    out = _run(["lspci", "-mm"])
    candidates: list[tuple[int, str, str]] = []
    for line in out.splitlines():
        fields = re.findall(r'"([^"]*)"', line)
        if len(fields) < 3:
            continue
        cls, vendor_field, device = fields[0].lower(), fields[1].lower(), fields[2]
        if "vga" in cls:
            priority = 0
        elif "3d controller" in cls:
            priority = 1
        elif "display controller" in cls:
            priority = 2
        else:
            continue
        if "nvidia" in vendor_field:
            vendor = "NVIDIA"
        elif "intel" in vendor_field:
            vendor = "Intel"
        elif (
            "amd" in vendor_field
            or "advanced micro devices" in vendor_field
            or re.search(r"\bati\b", vendor_field)
        ):
            vendor = "AMD"
        else:
            vendor = ""
        candidates.append((priority, vendor, device))
    if not candidates:
        return "", ""
    candidates.sort(key=lambda item: item[0])
    _, vendor, name = candidates[0]
    return vendor, name


def _systemctl_state(unit: str) -> str:
    return _cached(f"systemctl:{unit}", _CACHE_TTL_SERVICE, lambda: _systemctl_state_uncached(unit))


def _systemctl_state_uncached(unit: str) -> str:
    try:
        r = subprocess.run(
            ["systemctl", "is-active", unit], capture_output=True, text=True, env=_C_ENV,
            timeout=5,
        )
    except (OSError, subprocess.SubprocessError):
        return "missing"
    s = (r.stdout or "").strip()
    if not s:
        return "missing"
    return s  # active / inactive / failed / unknown


def _scx_running() -> str:
    """Çalışan scx scheduler adını döner ('' = yok)."""
    cur = _read("/sys/kernel/sched_ext/root/ops")
    if cur:
        return cur
    # alternatif: process arama
    for name in ("scx_bpfland", "scx_lavd", "scx_rusty", "scx_rustland", "scx_simple", "scx_flash"):
        if subprocess.run(["pgrep", "-x", name], capture_output=True, env=_C_ENV).returncode == 0:
            return name
    return ""


def _detect_amd_gpu_level() -> str:
    """AMD GPU performans seviyesi (power_dpm_force_performance_level); okunamazsa ''."""
    try:
        paths = sorted(Path("/sys/class/drm").glob("card*/device/power_dpm_force_performance_level"))
    except OSError:
        return ""
    for p in paths:
        try:
            txt = p.read_text().strip()
        except OSError:
            continue
        if txt:
            return txt
    return ""


def _detect_amd_x3d() -> tuple[str, str]:
    """(mode, path) — AMD 3D V-Cache modu. 6.13+ kernelinde driver yolu değişti."""
    candidates = [
        Path("/sys/bus/platform/drivers/amd_x3d_vcache"),
        Path("/sys/bus/wmi/drivers/amd_x3d_vcache"),
    ]
    for base in candidates:
        if not base.exists():
            continue
        for p in base.glob("*/amd_x3d_mode"):
            try:
                txt = p.read_text().strip()
                m = re.search(r"\[(\w+)\]", txt)
                return (m.group(1) if m else txt), str(p)
            except OSError:
                continue
    return "", ""


def _zram_size() -> int:
    """Toplam zram disksize (bytes)."""
    total = 0
    for p in Path("/sys/block").glob("zram*/disksize"):
        with contextlib.suppress(OSError, ValueError):
            total += int(p.read_text().strip() or 0)
    return total


def _detect_desktop_env() -> str:
    de = os.environ.get("XDG_CURRENT_DESKTOP", "")
    if de:
        return de
    return os.environ.get("DESKTOP_SESSION", "")


def _kwin_config(key: str) -> str:
    """kwinrc [Compositing] bölümünden anahtar okur (kreadconfig6/5)."""
    return _cached(f"kwin:{key}", _CACHE_TTL_SERVICE, lambda: _kwin_config_uncached(key))


def _kwin_config_uncached(key: str) -> str:
    tool = shutil.which("kreadconfig6") or shutil.which("kreadconfig5")
    if not tool:
        return ""
    try:
        r = subprocess.run(
            [tool, "--file", "kwinrc", "--group", "Compositing", "--key", key],
            capture_output=True, text=True, timeout=3, env=_C_ENV,
        )
        return (r.stdout or "").strip()
    except (OSError, subprocess.SubprocessError):
        return ""


def _pipewire_rt_active() -> bool:
    """PipeWire daemon RT priority alıyor mu?"""
    return bool(_cached("pipewire_rt", 10.0, _pipewire_rt_active_uncached))


def _pipewire_rt_active_uncached() -> bool:
    try:
        r = subprocess.run(
            ["pgrep", "-x", "pipewire"],
            capture_output=True, text=True, env=_C_ENV,
        )
        if not r.stdout.strip():
            return False
        pid = r.stdout.strip().splitlines()[0]
        sched = Path(f"/proc/{pid}/sched").read_text(errors="ignore")
        # SCHED_FIFO veya SCHED_RR varsa RT
        return "SCHED_FIFO" in sched or "SCHED_RR" in sched or "policy=1" in sched or "policy=2" in sched
    except (OSError, subprocess.SubprocessError):
        return False


def _cachyos_pkg_cached() -> str:
    def _query() -> str:
        out = _run(["pacman", "-Qq"])
        for line in out.splitlines():
            if line.startswith("linux-cachyos"):
                return line
        return ""
    return str(_cached("cachyos_kernel_pkg", _CACHE_TTL_STATIC, _query))


def read_status() -> Status:
    st = Status()
    st.kernel = os.uname().release
    st.is_cachyos_kernel = "cachyos" in st.kernel
    if st.is_cachyos_kernel and _has_cached("pacman"):
        st.cachyos_kernel_pkg = _cachyos_pkg_cached()

    st.cpu_vendor, st.cpu_model, st.cpu_driver = _detect_cpu()
    st.cpu_governor = _read("/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor")
    st.epp = _read("/sys/devices/system/cpu/cpu0/cpufreq/energy_performance_preference")

    # power-profiles-daemon
    if _has_cached("powerprofilesctl"):
        st.power_profile = str(_cached(
            "ppd_current", _CACHE_TTL_SERVICE,
            lambda: _run(["powerprofilesctl", "get"]).strip(),
        ))
        st.ppd_profiles = _ppd_profiles_cached()

    # sched-ext
    st.scx_running = _scx_running()
    if _has_cached("systemctl"):
        st.scx_loader_service = _systemctl_state("scx_loader.service")
        st.scx_loader_active = st.scx_loader_service == "active"
        st.ananicy_service = _systemctl_state("ananicy-cpp.service")
        if st.ananicy_service == "missing":
            st.ananicy_service = _systemctl_state("ananicy.service")
        st.irqbalance_service = _systemctl_state("irqbalance.service")
        st.ppd_service = _systemctl_state("power-profiles-daemon.service")

    # Ağ
    st.tcp_cc = _read("/proc/sys/net/ipv4/tcp_congestion_control")
    st.tcp_qdisc = _read("/proc/sys/net/core/default_qdisc") or _run(
        ["sysctl", "-n", "net.core.default_qdisc"]
    ).strip()

    # Bellek
    with contextlib.suppress(ValueError):
        st.swappiness = int(_read("/proc/sys/vm/swappiness") or 60)
    with contextlib.suppress(ValueError):
        st.vm_max_map_count = int(_read("/proc/sys/vm/max_map_count") or 0)
    thp = _read("/sys/kernel/mm/transparent_hugepage/enabled")
    m = re.search(r"\[(\w+)\]", thp)
    st.thp = m.group(1) if m else thp

    # zram / zswap
    st.zram_size = _zram_size()
    st.zram_active = st.zram_size > 0
    st.zswap_enabled = _read("/sys/module/zswap/parameters/enabled").upper() == "Y"

    # GPU
    st.gpu_vendor, st.gpu_name = _detect_gpu()
    st.amd_gpu_level = _detect_amd_gpu_level()
    st.amd_x3d_mode, st.amd_x3d_path = _detect_amd_x3d()

    # mitigations / split-lock
    cmdline = _read("/proc/cmdline")
    st.mitigations_off = "mitigations=off" in cmdline
    m = re.search(r"split_lock_detect=(\w+)", cmdline)
    st.split_lock_detect = m.group(1) if m else ""

    # Masaüstü ortamı
    st.compositor = os.environ.get("XDG_SESSION_TYPE", "") or "unknown"
    st.desktop_env = _detect_desktop_env()

    # KWin (KDE) compositing ayarları — AllowTearing ve LatencyPolicy
    if st.is_kde:
        st.kwin_allow_tearing = _kwin_config("AllowTearing").lower() == "true"
        st.kwin_latency_policy = _kwin_config("LatencyPolicy")

    # PipeWire RT
    st.pipewire_rt = _pipewire_rt_active()

    # Paketler (önbellekli — kurulum/kaldırma sonrası clear_status_cache çağrılır)
    st.has_gamemode = _has_cached("gamemoded") or _pkg_cached("gamemode")
    st.has_gamescope = _has_cached("gamescope") or _pkg_cached("gamescope")
    st.has_mangohud = _has_cached("mangohud") or _pkg_cached("mangohud")
    st.has_game_performance = _has_cached("game-performance")
    st.has_scx_loader = _has_cached("scx_loader") or _pkg_cached("scx-scheds")
    st.has_cachyos_gaming_meta = _pkg_cached("cachyos-gaming-meta")
    st.has_cachyos_gaming_apps = _pkg_cached("cachyos-gaming-applications")
    st.has_proton_cachyos = _pkg_cached("proton-cachyos") or _pkg_cached("proton-cachyos-slr")
    st.has_ananicy_cpp = _pkg_cached("ananicy-cpp") or _has_cached("ananicy-cpp")
    st.has_irqbalance = _pkg_cached("irqbalance") or _has_cached("irqbalance")
    st.has_cpupower = _has_cached("cpupower")
    st.has_qdbus = _has_cached("qdbus6") or _has_cached("qdbus")

    return st
