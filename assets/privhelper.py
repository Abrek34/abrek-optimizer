#!/usr/bin/python3
"""Abrek Optimizer ayrıcalıklı yardımcı (pkexec ile root olarak çalışır).

Güvenlik ilkeleri:
  * Yalnızca bu dosyada tanımlı beyaz liste işlemleri çalıştırılır.
  * Kullanıcı girdisi asla shell'e verilmez; tüm dış komutlar argv listesiyle çağrılır.
  * Dosya yazımları yalnızca sabit sistem yollarına yapılır; değerler doğrulanır.
  * İstek stdin'den JSON olarak okunur (argv'de kullanıcı verisi taşınmaz).
  * Tüm istek, herhangi bir işlem çalıştırılmadan önce baştan doğrulanır (fail-closed).

Protokol:
  stdin  : {"version": 1, "ops": [{"op": "...", ...}], "stop_on_error": true}
  stdout : insan okunur satırlar + son satırda ``__ABREK_RESULT__ {json}``
  çıkış  : 0 tümü başarılı, 1 işlem hatası, 2 geçersiz istek / yetki yok
"""
from __future__ import annotations

import contextlib
import glob
import json
import os
import pwd
import re
import shutil
import stat
import subprocess
import sys
import tempfile
import time
from typing import Any

HELPER_VERSION = 1
MARKER = "__ABREK_RESULT__ "
MAX_REQUEST_BYTES = 256 * 1024
MAX_OPS = 200
SAFE_PATH = "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin"

SYSCTL_CONF = "/etc/sysctl.d/99-abrekoptimizer.conf"
SYSCTL_BAK = "/etc/sysctl.d/99-abrekoptimizer.bak"
SCX_TOML = "/etc/scx_loader.toml"
SCHED_EXT_DIR = "/sys/kernel/sched_ext"
PIPEWIRE_RT_CONF = "/etc/security/limits.d/95-pipewire-rt.conf"
ZRAM_CONF = "/etc/systemd/zram-generator.conf"
CONFIG_BACKUP_DIR = "/var/lib/abrek-optimizer/config-backups"
CONFIG_FILE_IDS = ("scx_loader", "zram_generator", "pipewire_rt")
MAX_CONFIG_BYTES = 128 * 1024

ALLOWED_SERVICES = frozenset({
    "scx_loader.service",
    "ananicy-cpp.service",
    "power-profiles-daemon.service",
    "irqbalance.service",
})
ALLOWED_CLEAN_DIRS = (
    "/var/cache/pacman/pkg",
    "/var/cache/apt/archives",
    "/var/cache/dnf",
    "/var/cache/zypp",
)
SCX_SCHEDULERS = ("scx_bpfland", "scx_lavd", "scx_rusty", "scx_rustland", "scx_flash")

PKG_NAME_RE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9@+._:-]*$")
SYSCTL_KEY_RE = re.compile(r"^[A-Za-z0-9_-]+(?:\.[A-Za-z0-9_-]+)*$")
# Yalnızca uygulamanın yönettiği güvenli sysctl anahtarları (kernel.modprobe vb. engellenir).
ALLOWED_SYSCTL_KEYS = frozenset({
    "vm.swappiness",
    "vm.max_map_count",
    "net.core.default_qdisc",
    "net.ipv4.tcp_congestion_control",
})
SYSCTL_VAL_RE = re.compile(r"^[A-Za-z0-9_.:+/-]{1,128}$")
SYSCTL_LINE_RE = re.compile(
    r"^([A-Za-z0-9_-]+(?:\.[A-Za-z0-9_-]+)*)\s*=\s*([A-Za-z0-9_.:+/-]{1,128})$"
)
GOVERNOR_RE = re.compile(r"^[A-Za-z0-9_-]{1,32}$")
EPP_RE = re.compile(r"^[A-Za-z0-9_-]{1,32}$")
AMD_LEVEL_RE = re.compile(r"^[A-Za-z0-9_]{1,40}$")
SCX_NAME_RE = re.compile(r"^[A-Za-z0-9_-]{1,64}$")
USER_RE = re.compile(r"^[A-Za-z_][A-Za-z0-9_.-]{0,31}$")
X3D_PATH_RE = re.compile(
    r"^/sys/(?:bus/platform|bus/wmi)/drivers/amd_x3d_vcache/[A-Za-z0-9_.:-]+/amd_x3d_mode$"
)
CPU_LIST_RE = re.compile(r"^[0-9]+(?:-[0-9]+)?(?:,[0-9]+(?:-[0-9]+)?)*$")
MAX_CPU_LIST_LEN = 128
MAX_CPU_ID = 65535
MAX_CPU_RANGE = 4096
MAX_CPU_TOTAL = 8192

PIPEWIRE_RT_CONTENT = (
    "@audio   - rtprio     95\n"
    "@audio   - memlock    unlimited\n"
    "@audio   - nice       -19\n"
)
ZRAM_CONTENT = (
    "[zram0]\n"
    "zram-size = ram / 2\n"
    "compression-algorithm = lz4\n"
)


class OpError(RuntimeError):
    """İşlem çalıştırma hatası (kullanıcıya gösterilebilir mesaj)."""


# ---------------------------------------------------------------------------
# Yardımcılar
# ---------------------------------------------------------------------------

def _bin(name: str) -> str | None:
    for d in SAFE_PATH.split(":"):
        p = os.path.join(d, name)
        if os.path.isfile(p) and os.access(p, os.X_OK):
            return p
    return None


def _require_bin(name: str) -> str:
    p = _bin(name)
    if not p:
        raise OpError(f"Gerekli komut bulunamadı: {name}")
    return p


def _clean_env() -> dict[str, str]:
    return {
        "PATH": SAFE_PATH,
        "LC_ALL": "C",
        "LANG": "C",
        "LANGUAGE": "C",
        "HOME": "/root",
        "TERM": "dumb",
        "DEBIAN_FRONTEND": "noninteractive",
    }


def _short(text: str, limit: int = 600) -> str:
    text = (text or "").strip()
    if len(text) > limit:
        return text[-limit:]
    return text


def _run(
    argv: list[str], *, check: bool = True, timeout: int = 300,
) -> subprocess.CompletedProcess[str]:
    try:
        r = subprocess.run(
            argv,
            capture_output=True,
            text=True,
            timeout=timeout,
            check=False,
            env=_clean_env(),
        )
    except FileNotFoundError as e:
        raise OpError(f"Komut bulunamadı: {argv[0]} ({e})") from e
    except subprocess.TimeoutExpired as e:
        raise OpError(f"Komut zaman aşımına uğradı: {argv[0]}") from e
    if check and r.returncode != 0:
        out = _short((r.stderr or "") + "\n" + (r.stdout or ""))
        raise OpError(f"{os.path.basename(argv[0])} başarısız (kod {r.returncode}): {out}")
    return r


def _output(r: subprocess.CompletedProcess[str]) -> str:
    return _short((r.stdout or "") + ("\n" + r.stderr if r.stderr else ""))


def _write_file(path: str, content: str, mode: int = 0o644) -> None:
    """Dosyayı aynı dizindeki geçici dosyaya yazıp ``os.replace`` ile atomik taşır."""
    directory = os.path.dirname(path) or "."
    try:
        st = os.lstat(path)
    except FileNotFoundError:
        st = None
    if st is not None and stat.S_ISLNK(st.st_mode):
        raise OpError(f"Simgesel bağlantı hedefe yazılamaz: {path}")
    fd, tmp = tempfile.mkstemp(prefix=".abrek-", suffix=".tmp", dir=directory)
    try:
        os.fchmod(fd, mode)
        with os.fdopen(fd, "w", encoding="utf-8") as f:
            fd = -1
            f.write(content)
            f.flush()
            os.fsync(f.fileno())
        os.replace(tmp, path)
        try:
            dir_fd = os.open(directory, os.O_RDONLY | getattr(os, "O_DIRECTORY", 0))
            try:
                os.fsync(dir_fd)
            finally:
                os.close(dir_fd)
        except OSError:
            pass
    except BaseException:
        if fd >= 0:
            os.close(fd)
        with contextlib.suppress(OSError):
            os.unlink(tmp)
        raise


def _config_path(file_id: str) -> str:
    if file_id == "scx_loader":
        return SCX_TOML
    if file_id == "zram_generator":
        return ZRAM_CONF
    if file_id == "pipewire_rt":
        return PIPEWIRE_RT_CONF
    raise OpError(f"Bilinmeyen yapılandırma dosyası: {file_id}")


def _read_config_state(path: str) -> tuple[bool, str]:
    """(var mı, içerik) döner; okunamayan dosyayı yokluk saymaz."""
    try:
        st = os.lstat(path)
    except FileNotFoundError:
        return False, ""
    except OSError as e:
        raise OpError(f"{path} okunamadı: {e}") from e
    if stat.S_ISLNK(st.st_mode):
        raise OpError(f"Simgesel bağlantı hedefi yönetilen yapılandırma olamaz: {path}")
    try:
        with open(path, encoding="utf-8", errors="replace") as f:
            return True, f.read()
    except FileNotFoundError:
        return False, ""
    except OSError as e:
        raise OpError(f"{path} okunamadı: {e}") from e


def _backup_config(file_id: str, path: str, exists: bool, content: str) -> str:
    backup_dir = CONFIG_BACKUP_DIR
    backup_path = os.path.join(backup_dir, f"{file_id}.json")
    payload = json.dumps(
        {
            "version": 1,
            "file": file_id,
            "path": path,
            "exists": exists,
            "content": content if exists else "",
        },
        ensure_ascii=False,
        indent=2,
    ) + "\n"
    try:
        os.makedirs(backup_dir, exist_ok=True)
        _write_file(backup_path, payload, mode=0o600)
    except OSError as e:
        raise OpError(f"Mevcut yapılandırma yedeklenemedi ({path}): {e}") from e
    return backup_path


def _clear_config_backup(file_id: str) -> None:
    with contextlib.suppress(OSError):
        os.unlink(os.path.join(CONFIG_BACKUP_DIR, f"{file_id}.json"))


def _write_managed_config(file_id: str, content: str, mode: int = 0o644) -> tuple[str, str | None]:
    """Yönetilen sistem yapılandırmasını atomik yazar; önceki hâli yedekler.

    Dönüş: (yol, yedek yolu veya içerik zaten aynıysa None).
    """
    path = _config_path(file_id)
    os.makedirs(os.path.dirname(path), exist_ok=True)
    exists, current = _read_config_state(path)
    if exists and current == content:
        return path, None
    backup = _backup_config(file_id, path, exists, current)
    try:
        _write_file(path, content, mode)
    except OpError:
        _clear_config_backup(file_id)
        raise
    except OSError as e:
        _clear_config_backup(file_id)
        raise OpError(f"{path} yazılamadı: {e}") from e
    return path, backup


def _read_file(path: str) -> str:
    try:
        with open(path, encoding="utf-8", errors="replace") as f:
            return f.read()
    except OSError:
        return ""


def _write_sysfs(path: str, value: str) -> None:
    with open(path, "w", encoding="utf-8") as f:
        f.write(value)


# ---------------------------------------------------------------------------
# Doğrulama
# ---------------------------------------------------------------------------

def _field(op: dict[str, Any], key: str) -> Any:
    if key not in op:
        raise ValueError(f"'{key}' alanı eksik")
    return op[key]


def _str_field(
    op: dict[str, Any], key: str, *, regex: re.Pattern[str] | None = None,
    allowed: frozenset[str] | tuple[str, ...] | None = None, max_len: int = 200,
) -> str:
    val = _field(op, key)
    if not isinstance(val, str) or not val or len(val) > max_len:
        raise ValueError(f"'{key}' geçersiz metin")
    if regex is not None and not regex.fullmatch(val):
        raise ValueError(f"'{key}' biçimi geçersiz: {val[:40]!r}")
    if allowed is not None and val not in allowed:
        raise ValueError(f"'{key}' izin verilen değerlerden biri değil: {val[:40]!r}")
    return val


def _bool_field(op: dict[str, Any], key: str, default: bool) -> bool:
    val = op.get(key, default)
    if not isinstance(val, bool):
        raise ValueError(f"'{key}' true/false olmalı")
    return val


def _int_field(
    op: dict[str, Any], key: str, *, default: int | None = None,
    lo: int | None = None, hi: int | None = None,
) -> int:
    val = op.get(key, default)
    if isinstance(val, bool) or not isinstance(val, int):
        raise ValueError(f"'{key}' tam sayı olmalı")
    if lo is not None and val < lo:
        raise ValueError(f"'{key}' en az {lo} olmalı")
    if hi is not None and val > hi:
        raise ValueError(f"'{key}' en fazla {hi} olmalı")
    return val


def _packages_field(op: dict[str, Any], key: str = "packages") -> list[str]:
    pkgs = _field(op, key)
    if not isinstance(pkgs, list) or not (1 <= len(pkgs) <= 50):
        raise ValueError("'packages' 1-50 paket içeren bir liste olmalı")
    out: list[str] = []
    for n in pkgs:
        if not isinstance(n, str) or len(n) > 128 or not PKG_NAME_RE.fullmatch(n):
            raise ValueError(f"geçersiz paket adı: {str(n)[:40]!r}")
        out.append(n)
    return out


def _sysctl_text(value: Any, field: str) -> str | None:
    if value is None:
        return None
    if not isinstance(value, str) or len(value) > 65536:
        raise ValueError(f"'{field}' metin olmalı (en fazla 64 KB)")
    for line in value.splitlines():
        s = line.strip()
        if not s or s.startswith("#"):
            continue
        m = SYSCTL_LINE_RE.fullmatch(s)
        if not m or m.group(1) not in ALLOWED_SYSCTL_KEYS:
            raise ValueError(f"'{field}' içinde geçersiz veya izin verilmeyen sysctl satırı: {s[:60]!r}")
    return value


def _v_governor(op: dict[str, Any]) -> dict[str, Any]:
    return {"op": "governor", "value": _str_field(op, "value", regex=GOVERNOR_RE)}


def _v_epp(op: dict[str, Any]) -> dict[str, Any]:
    return {"op": "epp", "value": _str_field(op, "value", regex=EPP_RE)}


def _v_config_restore(op: dict[str, Any]) -> dict[str, Any]:
    file_id = _str_field(op, "file", allowed=tuple(sorted(CONFIG_FILE_IDS)))
    exists = op.get("exists")
    if not isinstance(exists, bool):
        raise ValueError("'exists' true/false olmalı")
    content = op.get("content")
    if exists:
        if not isinstance(content, str) or len(content) > MAX_CONFIG_BYTES:
            raise ValueError(f"'content' metin olmalı (en fazla {MAX_CONFIG_BYTES} bayt)")
    else:
        if content is not None:
            raise ValueError("'content' dosya yokken null olmalı")
    return {
        "op": "config_restore",
        "file": file_id,
        "exists": exists,
        "content": content if exists else None,
    }


def _v_scx_restart(op: dict[str, Any]) -> dict[str, Any]:
    out = {"op": "scx_restart"}
    if "enabled" in op and op["enabled"] is not None:
        out["enabled"] = _bool_field(op, "enabled", True)
    return out


def _v_sysctl(op: dict[str, Any]) -> dict[str, Any]:
    vals = _field(op, "values")
    if not isinstance(vals, dict) or not (1 <= len(vals) <= 32):
        raise ValueError("'values' 1-32 anahtar içeren bir nesne olmalı")
    out: dict[str, str] = {}
    for k, v in vals.items():
        if not isinstance(k, str) or not SYSCTL_KEY_RE.fullmatch(k) or k not in ALLOWED_SYSCTL_KEYS:
            raise ValueError(f"geçersiz veya izin verilmeyen sysctl anahtarı: {str(k)[:60]!r}")
        if not isinstance(v, str) or not SYSCTL_VAL_RE.fullmatch(v):
            raise ValueError(f"geçersiz sysctl değeri ({k}): {str(v)[:60]!r}")
        out[k] = v
    return {"op": "sysctl", "values": out, "persist": _bool_field(op, "persist", False)}


def _v_sysctl_revert(op: dict[str, Any]) -> dict[str, Any]:
    return {"op": "sysctl_revert"}


def _parse_cpu_list(
    text: str, *, field: str = "cpus", max_len: int = MAX_CPU_LIST_LEN,
    max_range: int = MAX_CPU_RANGE, max_total: int = MAX_CPU_TOTAL,
) -> list[int]:
    """Katı CPU listesi ayrıştırır (`0-3,8`); bozuk/boş parçayı reddeder."""
    if not isinstance(text, str) or not text or len(text) > max_len:
        raise ValueError(f"'{field}' geçersiz CPU listesi")
    if not CPU_LIST_RE.fullmatch(text):
        raise ValueError(f"'{field}' biçimi geçersiz: {text[:40]!r}")
    cpus: set[int] = set()
    for part in text.split(","):
        if "-" in part:
            a_s, b_s = part.split("-", 1)
            a, b = int(a_s), int(b_s)
            if a > b:
                raise ValueError(f"'{field}' CPU aralığı ters: {part!r}")
            if b > MAX_CPU_ID:
                raise ValueError(f"'{field}' CPU numarası çok büyük: {b}")
            if b - a > max_range:
                raise ValueError(f"'{field}' CPU aralığı çok geniş: {part!r}")
            nums = range(a, b + 1)
        else:
            n = int(part)
            if n > MAX_CPU_ID:
                raise ValueError(f"'{field}' CPU numarası çok büyük: {n}")
            nums = (n,)
        for n in nums:
            cpus.add(n)
            if len(cpus) > max_total:
                raise ValueError(f"'{field}' çok fazla CPU içeriyor")
    if not cpus:
        raise ValueError(f"'{field}' boş olamaz")
    return sorted(cpus)


def _format_cpu_list(cpus: list[int]) -> str:
    if not cpus:
        return ""
    parts: list[str] = []
    start = prev = cpus[0]
    for n in cpus[1:]:
        if n == prev + 1:
            prev = n
            continue
        parts.append(str(start) if start == prev else f"{start}-{prev}")
        start = prev = n
    parts.append(str(start) if start == prev else f"{start}-{prev}")
    return ",".join(parts)


def _v_irq_affinity(op: dict[str, Any]) -> dict[str, Any]:
    irq = _int_field(op, "irq", lo=1, hi=65535)
    raw = _str_field(op, "cpus", regex=CPU_LIST_RE, max_len=MAX_CPU_LIST_LEN)
    cpus = _parse_cpu_list(raw)
    return {"op": "irq_affinity", "irq": irq, "cpus": _format_cpu_list(cpus)}


def _v_sysctl_restore_files(op: dict[str, Any]) -> dict[str, Any]:
    return {
        "op": "sysctl_restore_files",
        "conf": _sysctl_text(op.get("conf"), "conf"),
        "bak": _sysctl_text(op.get("bak"), "bak"),
    }


def _v_thp(op: dict[str, Any]) -> dict[str, Any]:
    return {"op": "thp", "mode": _str_field(op, "mode", allowed=("always", "madvise", "never"))}


def _v_x3d(op: dict[str, Any]) -> dict[str, Any]:
    path = op.get("path") or None
    if path is not None and (
        not isinstance(path, str) or len(path) > 300 or not X3D_PATH_RE.fullmatch(path)
    ):
        raise ValueError("geçersiz AMD x3d sysfs yolu")
    return {"op": "x3d", "mode": _str_field(op, "mode", allowed=("cache", "frequency")), "path": path}


def _v_amd_gpu_level(op: dict[str, Any]) -> dict[str, Any]:
    return {"op": "amd_gpu_level", "level": _str_field(op, "level", regex=AMD_LEVEL_RE)}


def _v_scx_set(op: dict[str, Any]) -> dict[str, Any]:
    return {
        "op": "scx_set",
        "name": _str_field(op, "name", regex=SCX_NAME_RE),
        "mode": _str_field(op, "mode", allowed=("gaming",)),
    }


def _v_scx_stop(op: dict[str, Any]) -> dict[str, Any]:
    out = {"op": "scx_stop"}
    if "enabled" in op and op["enabled"] is not None:
        out["enabled"] = _bool_field(op, "enabled", True)
    return out


def _v_service(op: dict[str, Any]) -> dict[str, Any]:
    return {
        "op": "service",
        "unit": _str_field(op, "unit", allowed=tuple(sorted(ALLOWED_SERVICES))),
        "action": _str_field(op, "action", allowed=("enable", "disable")),
        "now": _bool_field(op, "now", True),
    }


def _v_pipewire_rt(op: dict[str, Any]) -> dict[str, Any]:
    return {"op": "pipewire_rt", "user": _str_field(op, "user", regex=USER_RE)}


def _v_zram_setup(op: dict[str, Any]) -> dict[str, Any]:
    return {"op": "zram_setup"}


def _v_pkg_install(op: dict[str, Any]) -> dict[str, Any]:
    return {"op": "pkg_install", "packages": _packages_field(op)}


def _v_pkg_remove(op: dict[str, Any]) -> dict[str, Any]:
    return {
        "op": "pkg_remove",
        "packages": _packages_field(op),
        "purge": _bool_field(op, "purge", True),
        "cascade": _bool_field(op, "cascade", False),
    }


def _v_pkg_autoremove(op: dict[str, Any]) -> dict[str, Any]:
    return {"op": "pkg_autoremove"}


def _v_pkg_clean_cache(op: dict[str, Any]) -> dict[str, Any]:
    return {"op": "pkg_clean_cache"}


def _v_clean_tmp(op: dict[str, Any]) -> dict[str, Any]:
    return {"op": "clean_tmp"}


def _v_journal_vacuum(op: dict[str, Any]) -> dict[str, Any]:
    return {"op": "journal_vacuum", "days": _int_field(op, "days", default=7, lo=1, hi=365)}


def _v_clean_dir(op: dict[str, Any]) -> dict[str, Any]:
    paths = _field(op, "paths")
    if not isinstance(paths, list) or not paths or len(paths) > len(ALLOWED_CLEAN_DIRS):
        raise ValueError("'paths' izin verilen önbellek dizinlerinden oluşan liste olmalı")
    out: list[str] = []
    for p in paths:
        if not isinstance(p, str) or p not in ALLOWED_CLEAN_DIRS:
            raise ValueError(f"izin verilmeyen temizleme yolu: {str(p)[:80]!r}")
        if p not in out:
            out.append(p)
    return {"op": "clean_dir", "paths": out}


VALIDATORS = {
    "governor": _v_governor,
    "epp": _v_epp,
    "sysctl": _v_sysctl,
    "sysctl_revert": _v_sysctl_revert,
    "sysctl_restore_files": _v_sysctl_restore_files,
    "config_restore": _v_config_restore,
    "irq_affinity": _v_irq_affinity,
    "thp": _v_thp,
    "x3d": _v_x3d,
    "amd_gpu_level": _v_amd_gpu_level,
    "scx_set": _v_scx_set,
    "scx_stop": _v_scx_stop,
    "scx_restart": _v_scx_restart,
    "service": _v_service,
    "pipewire_rt": _v_pipewire_rt,
    "zram_setup": _v_zram_setup,
    "pkg_install": _v_pkg_install,
    "pkg_remove": _v_pkg_remove,
    "pkg_autoremove": _v_pkg_autoremove,
    "pkg_clean_cache": _v_pkg_clean_cache,
    "clean_tmp": _v_clean_tmp,
    "journal_vacuum": _v_journal_vacuum,
    "clean_dir": _v_clean_dir,
}


def validate_op(op: Any) -> dict[str, Any]:
    """Tek bir işlemi doğrular ve normalize edilmiş kopyasını döndürür."""
    if not isinstance(op, dict):
        raise ValueError("işlem bir nesne olmalı")
    name = op.get("op")
    if not isinstance(name, str) or name not in VALIDATORS:
        raise ValueError(f"bilinmeyen işlem: {str(name)[:40]!r}")
    return VALIDATORS[name](op)


# ---------------------------------------------------------------------------
# İşlem uygulayıcıları
# ---------------------------------------------------------------------------

def _sysctl_bin() -> str:
    return _require_bin("sysctl")


def _proc_sys_path(key: str) -> str:
    return "/proc/sys/" + key.replace(".", "/")


def _sysctl_get(key: str) -> str:
    try:
        with open(_proc_sys_path(key), encoding="utf-8") as f:
            return f.read().strip()
    except OSError:
        pass
    r = _run([_sysctl_bin(), "-n", key], check=False)
    return (r.stdout or "").strip() if r.returncode == 0 else ""


def _sysctl_set(key: str, val: str) -> None:
    try:
        with open(_proc_sys_path(key), "w", encoding="utf-8") as f:
            f.write(val + "\n")
        return
    except OSError:
        pass
    r = _run([_sysctl_bin(), "-w", f"{key}={val}"], check=False)
    if r.returncode != 0:
        raise OpError(f"sysctl {key}={val} uygulanamadı: {_output(r)}")


def _conf_key_set(content: str, key: str) -> bool:
    pat = re.compile(r"^\s*" + re.escape(key) + r"\s*=")
    return any(pat.match(line) for line in content.splitlines())


def _conf_remove_key(content: str, key: str) -> str:
    pat = re.compile(r"^\s*" + re.escape(key) + r"\s*=")
    lines = [ln for ln in content.splitlines() if not pat.match(ln)]
    return "\n".join(lines) + ("\n" if lines else "")


def _op_governor(op: dict[str, Any]) -> str:
    value = op["value"]
    cpupower = _bin("cpupower")
    cpu_out = ""
    if cpupower:
        r = _run([cpupower, "frequency-set", "-g", value], check=False)
        if r.returncode == 0:
            return f"CPU governor -> {value}"
        cpu_out = _output(r)
    paths = sorted(glob.glob("/sys/devices/system/cpu/cpu*/cpufreq/scaling_governor"))
    written = 0
    errors: list[str] = []
    for p in paths:
        try:
            _write_sysfs(p, value)
            written += 1
        except OSError as e:
            errors.append(f"{p}: {e}")
    if written:
        return f"CPU governor -> {value} ({written} CPU)"
    detail = cpu_out or "; ".join(errors[:3]) or "cpufreq sysfs bulunamadı"
    raise OpError(f"CPU governor '{value}' uygulanamadı: {detail}")


def _op_epp(op: dict[str, Any]) -> str:
    value = op["value"]
    paths = sorted(glob.glob("/sys/devices/system/cpu/cpu*/cpufreq/energy_performance_preference"))
    if not paths:
        raise OpError("EPP sysfs bulunamadı (amd-pstate yok).")
    written = 0
    errors: list[str] = []
    for p in paths:
        try:
            _write_sysfs(p, value)
            written += 1
        except OSError as e:
            errors.append(f"{p}: {e}")
    if not written:
        raise OpError("EPP yazılamadı: " + "; ".join(errors[:3]))
    return f"EPP -> {value} ({written} CPU)"


def _restore_file_state(path: str, existed: bool, content: str) -> str | None:
    """Dosyayı önceki (var/yok, içerik) durumuna döndürür; hatayı metin olarak döner."""
    try:
        if existed:
            _write_file(path, content, 0o644)
        else:
            with contextlib.suppress(FileNotFoundError):
                os.unlink(path)
        return None
    except (OSError, OpError) as e:
        return str(e)


def _op_sysctl(op: dict[str, Any]) -> str:
    values: dict[str, str] = op["values"]
    runtime_prev = {key: _sysctl_get(key) for key in values}
    persisted: tuple[bool, str, bool, str] | None = None
    if op["persist"]:
        os.makedirs(os.path.dirname(SYSCTL_CONF), exist_ok=True)
        conf_exists, conf_old = _read_config_state(SYSCTL_CONF)
        bak_exists, bak_old = _read_config_state(SYSCTL_BAK)
        conf = conf_old
        bak = bak_old
        for key, val in values.items():
            if not _conf_key_set(bak, key):
                prev = runtime_prev.get(key, "")
                if prev:
                    bak += f"{key} = {prev}\n"
            conf = _conf_remove_key(conf, key)
            conf += f"{key} = {val}\n"
        try:
            _write_file(SYSCTL_BAK, bak)
            _write_file(SYSCTL_CONF, conf)
        except (OSError, OpError) as e:
            problems: list[str] = []
            for path, existed, old in (
                (SYSCTL_BAK, bak_exists, bak_old),
                (SYSCTL_CONF, conf_exists, conf_old),
            ):
                err = _restore_file_state(path, existed, old)
                if err:
                    problems.append(f"{path}: {err}")
            detail = f" ({'; '.join(problems)})" if problems else " (önceki dosyalar korundu)"
            raise OpError(f"sysctl yapılandırması yazılamadı: {e}{detail}") from e
        persisted = (conf_exists, conf_old, bak_exists, bak_old)
    try:
        for key, val in values.items():
            _sysctl_set(key, val)
    except (OpError, OSError) as e:
        for key, prev in runtime_prev.items():
            if prev:
                with contextlib.suppress(OpError, OSError):
                    _sysctl_set(key, prev)
        if persisted is not None:
            conf_exists, conf_old, bak_exists, bak_old = persisted
            _restore_file_state(SYSCTL_CONF, conf_exists, conf_old)
            _restore_file_state(SYSCTL_BAK, bak_exists, bak_old)
        raise OpError(f"sysctl uygulanamadı: {e}") from e
    summary = ", ".join(f"{k}={v}" for k, v in values.items())
    if op["persist"]:
        return f"sysctl uygulandı ve kaydedildi: {summary}"
    return f"sysctl uygulandı: {summary}"


def _op_sysctl_revert(op: dict[str, Any]) -> str:
    removed = False
    bak_exists, bak_content = _read_config_state(SYSCTL_BAK)
    if bak_exists:
        for line in bak_content.splitlines():
            s = line.strip()
            if not s or s.startswith("#") or "=" not in s:
                continue
            key, val = (part.strip() for part in s.split("=", 1))
            if (
                not key or not val or key not in ALLOWED_SYSCTL_KEYS
                or not SYSCTL_KEY_RE.fullmatch(key) or not SYSCTL_VAL_RE.fullmatch(val)
            ):
                continue
            with contextlib.suppress(OpError):
                _sysctl_set(key, val)
        try:
            os.unlink(SYSCTL_BAK)
            removed = True
        except FileNotFoundError:
            pass
        except OSError as e:
            raise OpError(f"{SYSCTL_BAK} kaldırılamadı: {e}") from e
    conf_exists, _ = _read_config_state(SYSCTL_CONF)
    if conf_exists:
        try:
            os.unlink(SYSCTL_CONF)
            removed = True
        except FileNotFoundError:
            pass
        except OSError as e:
            raise OpError(f"{SYSCTL_CONF} kaldırılamadı: {e}") from e
    if removed:
        return "Abrek sysctl ayarları geri alındı; orijinal runtime değerleri uygulandı."
    return "Geri alınacak ayar yok."


def _op_sysctl_restore_files(op: dict[str, Any]) -> str:
    os.makedirs(os.path.dirname(SYSCTL_CONF), exist_ok=True)
    prev = {
        SYSCTL_CONF: _read_config_state(SYSCTL_CONF),
        SYSCTL_BAK: _read_config_state(SYSCTL_BAK),
    }
    try:
        for path, new_content in ((SYSCTL_CONF, op["conf"]), (SYSCTL_BAK, op["bak"])):
            if new_content is None:
                with contextlib.suppress(FileNotFoundError):
                    os.unlink(path)
            else:
                _write_file(path, new_content)
    except (OSError, OpError) as e:
        problems: list[str] = []
        for path, (existed, old) in prev.items():
            err = _restore_file_state(path, existed, old)
            if err:
                problems.append(f"{path}: {err}")
        detail = f" ({'; '.join(problems)})" if problems else " (önceki dosyalar geri yüklendi)"
        raise OpError(f"Abrek sysctl dosyaları geri yüklenemedi: {e}{detail}") from e
    if op["conf"] or op["bak"]:
        r = _run([_sysctl_bin(), "--system"], check=False)
        if r.returncode != 0:
            return f"Abrek sysctl dosyaları geri yüklendi (sysctl --system uyarısı: {_output(r)})"
    return "Abrek sysctl dosyaları geri yüklendi."


def _op_thp(op: dict[str, Any]) -> str:
    path = "/sys/kernel/mm/transparent_hugepage/enabled"
    try:
        _write_sysfs(path, op["mode"])
    except OSError as e:
        raise OpError(f"THP ayarlanamadı: {e}") from e
    return f"THP -> {op['mode']}"


def _op_x3d(op: dict[str, Any]) -> str:
    mode = op["mode"]
    if op["path"]:
        paths = [op["path"]] if os.path.exists(op["path"]) else []
    else:
        paths = sorted(set(
            glob.glob("/sys/bus/platform/drivers/amd_x3d_vcache/*/amd_x3d_mode")
            + glob.glob("/sys/bus/wmi/drivers/amd_x3d_vcache/*/amd_x3d_mode")
        ))
    if not paths:
        return "AMD 3D V-Cache sysfs bulunamadı."
    written = 0
    errors: list[str] = []
    for p in paths:
        try:
            _write_sysfs(p, mode)
            written += 1
        except OSError as e:
            errors.append(f"{p}: {e}")
    if not written:
        raise OpError("AMD x3d yazılamadı: " + "; ".join(errors[:3]))
    return f"AMD x3d -> {mode}"


def _op_amd_gpu_level(op: dict[str, Any]) -> str:
    level = op["level"]
    paths = sorted(glob.glob("/sys/class/drm/card*/device/power_dpm_force_performance_level"))
    if not paths:
        return f"AMD GPU sysfs bulunamadı ({level} uygulanmadı)."
    written = 0
    errors: list[str] = []
    for p in paths:
        try:
            _write_sysfs(p, level)
            written += 1
        except OSError as e:
            errors.append(f"{p}: {e}")
    if not written:
        raise OpError(
            "AMD GPU performans seviyesi yazılamadı (sürücü meşgul veya desteklemiyor): "
            + "; ".join(errors[:3])
        )
    return f"AMD GPU -> {level}"


def _op_config_restore(op: dict[str, Any]) -> str:
    file_id = op["file"]
    path = _config_path(file_id)
    if op["exists"]:
        os.makedirs(os.path.dirname(path), exist_ok=True)
        try:
            _write_file(path, op["content"] or "", 0o644)
        except OSError as e:
            raise OpError(f"{path} geri yüklenemedi: {e}") from e
        _clear_config_backup(file_id)
        return f"{path} önceki içeriğine geri yüklendi."
    try:
        st = os.lstat(path)
    except FileNotFoundError:
        _clear_config_backup(file_id)
        return f"{path} zaten yoktu."
    except OSError as e:
        raise OpError(f"{path} okunamadı: {e}") from e
    if stat.S_ISLNK(st.st_mode):
        raise OpError(f"Simgesel bağlantı hedefi yönetilen yapılandırma olamaz: {path}")
    try:
        os.unlink(path)
    except FileNotFoundError:
        _clear_config_backup(file_id)
        return f"{path} zaten yoktu."
    except OSError as e:
        raise OpError(f"{path} kaldırılamadı: {e}") from e
    _clear_config_backup(file_id)
    return f"{path} kaldırıldı (önceki durumda yoktu)."


def _scx_state(systemctl: str) -> str:
    time.sleep(1)
    ops_path = os.path.join(SCHED_EXT_DIR, "root", "ops")
    ops_now = _read_file(ops_path).strip() or "(scheduler henüz yüklenmedi)"
    st = _run([systemctl, "is-active", "scx_loader.service"], check=False)
    state = (st.stdout or "").strip() or "bilinmiyor"
    return f"Aktif scheduler: {ops_now} | scx_loader: {state}"


def _service_active_enabled(systemctl: str, unit: str) -> tuple[bool, bool]:
    act = _run([systemctl, "is-active", unit], check=False)
    en = _run([systemctl, "is-enabled", unit], check=False)
    active = (act.stdout or "").strip() == "active"
    enabled_state = (en.stdout or "").strip()
    return active, enabled_state in ("enabled", "enabled-runtime")


def _restore_scx_service(systemctl: str, was_active: bool, was_enabled: bool) -> str | None:
    errors: list[str] = []
    steps = [
        [systemctl, "enable" if was_enabled else "disable", "scx_loader.service"],
        [systemctl, "restart" if was_active else "stop", "scx_loader.service"],
    ]
    for argv in steps:
        r = _run(argv, check=False)
        if r.returncode != 0:
            detail = _output(r) or str(r.returncode)
            errors.append(f"{' '.join(argv[1:])}: {detail}")
    return "; ".join(errors) if errors else None


def _wait_scx_loaded(systemctl: str, name: str, attempts: int = 6) -> None:
    base = name[4:] if name.startswith("scx_") else name
    ops_path = os.path.join(SCHED_EXT_DIR, "root", "ops")
    last = ""
    for _ in range(attempts):
        time.sleep(0.5)
        st = _run([systemctl, "is-active", "scx_loader.service"], check=False)
        state = (st.stdout or "").strip()
        ops_now = _read_file(ops_path).strip()
        if state == "active" and ops_now and (base in ops_now or name in ops_now):
            return
        last = f"scx_loader={state or '?'}, aktif scheduler={ops_now or '(yok)'}"
    raise OpError(f"scx scheduler yüklenmedi ({last})")


def _op_scx_set(op: dict[str, Any]) -> str:
    name = op["name"]
    if not name.startswith("scx_") or not SCX_NAME_RE.fullmatch(name):
        raise OpError(f"Geçersiz scheduler adı: {name}")
    systemctl = _require_bin("systemctl")
    if not os.path.isdir(SCHED_EXT_DIR):
        raise OpError(
            "Çekirdek sched_ext desteklemiyor (/sys/kernel/sched_ext yok); "
            "scx yapılandırması yazılmadı."
        )
    if not _bin(name):
        raise OpError(
            f"Scheduler ikilisi kurulu değil: {name}; scx yapılandırması yazılmadı."
        )
    content = (
        f'default_sched = "{name}"\n'
        'default_mode = "Gaming"\n'
        "\n"
        f"[scheds.{name}]\n"
        "auto_mode = []\n"
        'gaming_mode = ["-m", "performance"]\n'
        "lowlatency_mode = []\n"
        "powersave_mode = []\n"
    )
    path = _config_path("scx_loader")
    existed, old_content = _read_config_state(path)
    was_active, was_enabled = _service_active_enabled(systemctl, "scx_loader.service")
    path, backup = _write_managed_config("scx_loader", content)
    try:
        _run([systemctl, "enable", "--now", "scx_loader.service"])
        _run([systemctl, "restart", "scx_loader.service"])
        _wait_scx_loaded(systemctl, name)
    except Exception as e:  # noqa: BLE001 - her hatada önceki duruma dön
        problems: list[str] = []
        cfg_err = _restore_file_state(path, existed, old_content)
        if cfg_err:
            problems.append(f"yapılandırma geri yazılamadı: {cfg_err}")
        elif backup is not None:
            _clear_config_backup("scx_loader")
        svc_err = _restore_scx_service(systemctl, was_active, was_enabled)
        if svc_err:
            problems.append(f"servis durumu geri yüklenemedi: {svc_err}")
        detail = (
            "; ".join(problems)
            if problems
            else "önceki yapılandırma ve servis durumu geri yüklendi"
        )
        raise OpError(f"scx ayarlanamadı: {e} ({detail})") from e
    msg = f"scx ayarlandı ({name}, Gaming). {_scx_state(systemctl)}"
    if backup:
        msg += f"\nÖnceki yapılandırma yedeklendi ({path}): {backup}"
    return msg


def _op_scx_restart(op: dict[str, Any]) -> str:
    systemctl = _require_bin("systemctl")
    enabled = op.get("enabled")
    if enabled is False:
        _run([systemctl, "restart", "scx_loader.service"])
    else:
        _run([systemctl, "enable", "--now", "scx_loader.service"])
        _run([systemctl, "restart", "scx_loader.service"])
    return f"scx_loader önceki yapılandırmayla yeniden başlatıldı. {_scx_state(systemctl)}"


def _op_scx_stop(op: dict[str, Any]) -> str:
    systemctl = _bin("systemctl")
    enabled = op.get("enabled")
    if systemctl:
        if enabled is True:
            _run([systemctl, "stop", "scx_loader.service"], check=False)
            _run([systemctl, "enable", "scx_loader.service"], check=False)
        else:
            _run([systemctl, "disable", "--now", "scx_loader.service"], check=False)
    pkill = _bin("pkill")
    if pkill:
        for s in SCX_SCHEDULERS:
            _run([pkill, "-x", s], check=False)
    return "scx kapatıldı."


def _op_service(op: dict[str, Any]) -> str:
    systemctl = _require_bin("systemctl")
    argv = [systemctl, op["action"]]
    if op["now"]:
        argv.append("--now")
    argv.append(op["unit"])
    _run(argv)
    return f"{op['unit']}: {op['action']}"


def _op_irq_affinity(op: dict[str, Any]) -> str:
    irq = op["irq"]
    cpus = op["cpus"]
    path = f"/proc/irq/{irq}/smp_affinity_list"
    if os.path.islink(path) or not os.path.isfile(path):
        raise OpError(f"IRQ {irq} için smp_affinity_list bulunamadı.")
    online_raw = _read_file("/sys/devices/system/cpu/online").strip()
    try:
        online = set(_parse_cpu_list(
            online_raw, field="online", max_len=256, max_range=8192, max_total=16384,
        ))
    except ValueError as e:
        raise OpError(f"Çevrimiçi CPU listesi okunamadı: {e}") from e
    wanted = set(_parse_cpu_list(cpus))
    missing = sorted(wanted - online)
    if missing:
        preview = _format_cpu_list(missing[:8])
        raise OpError(f"IRQ {irq}: çevrimdışı CPU(lar) hedef olamaz: {preview}")
    before = _read_file(path).strip()
    try:
        _write_sysfs(path, cpus + "\n")
    except OSError as e:
        raise OpError(f"IRQ {irq} CPU listesi yazılamadı: {e}") from e
    after = _read_file(path).strip() or cpus
    return f"IRQ {irq}: CPU {before or '?'} -> {after} (geçici; oturumda geri alınır)"


def _op_pipewire_rt(op: dict[str, Any]) -> str:
    user = op["user"]
    try:
        pwd.getpwnam(user)
    except KeyError as e:
        raise OpError(f"Kullanıcı bulunamadı: {user}") from e
    # pkexec ile çağrıldıysa yalnızca çağıran kullanıcı için işlem yapılabilir.
    caller_uid = os.environ.get("PKEXEC_UID", "")
    if caller_uid.isdigit():
        try:
            caller = pwd.getpwuid(int(caller_uid)).pw_name
        except KeyError:
            caller = ""
        if caller and caller != user:
            raise OpError("PipeWire ayarı yalnızca çağıran kullanıcı için yapılabilir.")
    path, backup = _write_managed_config("pipewire_rt", PIPEWIRE_RT_CONTENT)
    gpasswd = _bin("gpasswd")
    if gpasswd:
        _run([gpasswd, "-a", user, "audio"], check=False)
    msg = "PipeWire RT limitleri yazıldı; kullanıcı audio grubuna eklendi (yeniden oturum açın)."
    if backup:
        msg += f"\nÖnceki yapılandırma yedeklendi ({path}): {backup}"
    return msg


def _detect_pm() -> tuple[str, str] | None:
    for pm, binary in (("pacman", "pacman"), ("apt", "apt-get"), ("dnf", "dnf"), ("zypper", "zypper")):
        p = _bin(binary)
        if p:
            return pm, p
    return None


def _pkg_install_names(pm: str, pm_bin: str, names: list[str]) -> None:
    if pm == "pacman":
        argv = [pm_bin, "-S", "--needed", "--noconfirm", *names]
    elif pm in ("apt", "dnf"):
        argv = [pm_bin, "install", "-y", *names]
    else:
        argv = [pm_bin, "--non-interactive", "install", *names]
    _run(argv, timeout=3600)


def _op_pkg_install(op: dict[str, Any]) -> str:
    pkgs = op["packages"]
    det = _detect_pm()
    if not det:
        raise OpError("Desteklenen paket yöneticisi bulunamadı (pacman/apt/dnf/zypper).")
    pm, pm_bin = det
    _pkg_install_names(pm, pm_bin, pkgs)
    return f"Paketler kuruldu ({pm}): {', '.join(pkgs)}"


def _op_pkg_remove(op: dict[str, Any]) -> str:
    pkgs: list[str] = op["packages"]
    det = _detect_pm()
    if not det:
        raise OpError("Desteklenen paket yöneticisi bulunamadı.")
    pm, pm_bin = det
    purge, cascade = op["purge"], op["cascade"]
    if pm == "pacman":
        flags = "R"
        if purge:
            flags += "ns"
        if cascade:
            flags += "c"
        _run([pm_bin, "-" + flags, "--noconfirm", *pkgs], timeout=3600)
    elif pm == "apt":
        action = "purge" if purge else "remove"
        _run([pm_bin, action, "-y", *pkgs], timeout=3600)
        if cascade:
            argv = [pm_bin, "autoremove", "-y"]
            if purge:
                argv.append("--purge")
            _run(argv, timeout=3600)
    elif pm == "dnf":
        _run([pm_bin, "remove", "-y", *pkgs], timeout=3600)
    else:
        _run([pm_bin, "--non-interactive", "remove", "--clean-deps", *pkgs], timeout=3600)
    return f"Paketler kaldırıldı ({pm}): {', '.join(pkgs)}"


def _op_pkg_autoremove(op: dict[str, Any]) -> str:
    det = _detect_pm()
    if not det:
        raise OpError("Desteklenen paket yöneticisi bulunamadı.")
    pm, pm_bin = det
    if pm == "pacman":
        r = _run([pm_bin, "-Qdtq"], check=False)
        names = [n for n in (r.stdout or "").split() if PKG_NAME_RE.fullmatch(n)]
        if not names:
            return "Kaldırılacak yetim paket yok."
        _run([pm_bin, "-Rns", "--noconfirm", *names], timeout=3600)
        return f"Yetim paketler kaldırıldı: {', '.join(names)}"
    if pm == "apt":
        _run([pm_bin, "autoremove", "--purge", "-y"], timeout=3600)
    elif pm == "dnf":
        _run([pm_bin, "autoremove", "-y"], timeout=3600)
    else:
        _run([pm_bin, "--non-interactive", "remove", "--clean-deps", "--auto-orphans"], timeout=3600)
    return f"Yetim paketler temizlendi ({pm})."


def _op_pkg_clean_cache(op: dict[str, Any]) -> str:
    det = _detect_pm()
    if not det:
        raise OpError("Desteklenen paket yöneticisi bulunamadı.")
    pm, pm_bin = det
    if pm == "pacman":
        _run([pm_bin, "-Sc", "--noconfirm"], timeout=1800)
    elif pm == "apt":
        _run([pm_bin, "clean"], timeout=600)
    elif pm == "dnf":
        _run([pm_bin, "clean", "all"], timeout=600)
    else:
        _run([pm_bin, "clean", "-a"], timeout=600)
    return f"Paket önbelleği temizlendi ({pm})."


def _op_clean_tmp(op: dict[str, Any]) -> str:
    find = _require_bin("find")
    r = _run(
        [
            find, "/tmp", "-mindepth", "1", "-mtime", "+1",
            "-not", "-path", "/tmp/.X11-unix/*",
            "-not", "-path", "/tmp/.ICE-unix/*",
            "-delete",
        ],
        check=False,
        timeout=600,
    )
    if r.returncode != 0:
        detail = _output(r) or "(hata çıktısı yok)"
        raise OpError(
            f"/tmp temizliği tamamlanamadı (kod {r.returncode}); "
            f"bazı dosyalar silinmiş olabilir (kısmi temizlik): {detail}"
        )
    return "/tmp içindeki 1 günden eski dosyalar temizlendi."


def _op_journal_vacuum(op: dict[str, Any]) -> str:
    journalctl = _require_bin("journalctl")
    r = _run([journalctl, f"--vacuum-time={op['days']}d"], timeout=300)
    tail = _output(r).splitlines()
    return tail[-1] if tail else "Journal logları temizlendi."


def _op_clean_dir(op: dict[str, Any]) -> str:
    removed = 0
    errors: list[str] = []
    for d in op["paths"]:
        if not os.path.isdir(d) or os.path.islink(d):
            continue
        try:
            entries = list(os.scandir(d))
        except OSError as e:
            errors.append(f"{d}: {e}")
            continue
        for entry in entries:
            try:
                if entry.is_symlink() or entry.is_file(follow_symlinks=False):
                    os.unlink(entry.path)
                elif entry.is_dir(follow_symlinks=False):
                    shutil.rmtree(entry.path)
                else:
                    os.unlink(entry.path)
                removed += 1
            except OSError as e:
                errors.append(f"{entry.path}: {e}")
    if errors and removed == 0:
        raise OpError("Önbellek temizlenemedi: " + "; ".join(errors[:3]))
    msg = f"Paket önbelleği temizlendi ({removed} öğe)."
    if errors:
        msg += f" {len(errors)} öğe atlandı."
    return msg


def _op_zram_setup(op: dict[str, Any]) -> str:
    det = _detect_pm()
    if not det:
        raise OpError("zram-generator için desteklenen paket yöneticisi bulunamadı.")
    pm, pm_bin = det
    pkg = "systemd-zram-generator" if pm in ("apt", "zypper") else "zram-generator"
    _pkg_install_names(pm, pm_bin, [pkg])
    systemctl = _require_bin("systemctl")
    path = _config_path("zram_generator")
    existed, old_content = _read_config_state(path)
    path, backup = _write_managed_config("zram_generator", ZRAM_CONTENT)
    try:
        _run([systemctl, "daemon-reload"])
        _run([systemctl, "start", "systemd-zram-setup@zram0.service"])
    except Exception as e:  # noqa: BLE001 - her hatada önceki yapılandırmaya dön
        cfg_err = _restore_file_state(path, existed, old_content)
        if cfg_err is None and backup is not None:
            _clear_config_backup("zram_generator")
        _run([systemctl, "daemon-reload"], check=False)
        detail = (
            f"yapılandırma geri yazılamadı: {cfg_err}"
            if cfg_err
            else "önceki yapılandırma geri yüklendi"
        )
        raise OpError(f"zram etkinleştirilemedi: {e} ({detail})") from e
    zramctl = _bin("zramctl")
    out = _output(_run([zramctl], check=False)) if zramctl else ""
    msg = "zram kuruldu."
    if backup:
        msg += f"\nÖnceki yapılandırma yedeklendi ({path}): {backup}"
    return msg + (f"\n{out}" if out else "")

HANDLERS = {
    "governor": _op_governor,
    "epp": _op_epp,
    "sysctl": _op_sysctl,
    "sysctl_revert": _op_sysctl_revert,
    "sysctl_restore_files": _op_sysctl_restore_files,
    "config_restore": _op_config_restore,
    "irq_affinity": _op_irq_affinity,
    "thp": _op_thp,
    "x3d": _op_x3d,
    "amd_gpu_level": _op_amd_gpu_level,
    "scx_set": _op_scx_set,
    "scx_stop": _op_scx_stop,
    "scx_restart": _op_scx_restart,
    "service": _op_service,
    "pipewire_rt": _op_pipewire_rt,
    "zram_setup": _op_zram_setup,
    "pkg_install": _op_pkg_install,
    "pkg_remove": _op_pkg_remove,
    "pkg_autoremove": _op_pkg_autoremove,
    "pkg_clean_cache": _op_pkg_clean_cache,
    "clean_tmp": _op_clean_tmp,
    "journal_vacuum": _op_journal_vacuum,
    "clean_dir": _op_clean_dir,
}


# ---------------------------------------------------------------------------
# İstek yürütme / giriş noktası
# ---------------------------------------------------------------------------

def execute_request(request: Any, emit=print) -> tuple[dict[str, Any], int]:
    """Doğrular ve işlemleri sırayla yürütür. (sonuç_sözlüğü, çıkış_kodu) döner."""
    if not isinstance(request, dict):
        return {"ok": False, "error": "İstek bir JSON nesnesi olmalı.", "results": []}, 2
    if request.get("version") != HELPER_VERSION:
        return {"ok": False, "error": "Desteklenmeyen istek sürümü.", "results": []}, 2
    raw_ops = request.get("ops")
    if not isinstance(raw_ops, list) or not (1 <= len(raw_ops) <= MAX_OPS):
        return {"ok": False, "error": f"'ops' 1-{MAX_OPS} işlem içermeli.", "results": []}, 2
    stop_on_error = request.get("stop_on_error", True)
    if not isinstance(stop_on_error, bool):
        return {"ok": False, "error": "'stop_on_error' true/false olmalı.", "results": []}, 2

    normalized: list[dict[str, Any]] = []
    for i, raw in enumerate(raw_ops):
        try:
            normalized.append(validate_op(raw))
        except ValueError as e:
            return {
                "ok": False,
                "error": f"Geçersiz işlem #{i + 1}: {e}",
                "results": [],
            }, 2

    total = len(normalized)
    results: list[dict[str, Any]] = []
    failed = False
    for idx, op in enumerate(normalized):
        name = op["op"]
        if failed and stop_on_error:
            results.append({
                "index": idx, "op": name, "ok": False, "skipped": True,
                "message": "önceki hata nedeniyle atlandı",
            })
            emit(f"[{idx + 1}/{total}] - {name}: atlandı")
            continue
        try:
            message = HANDLERS[name](op) or "tamamlandı"
        except Exception as e:  # noqa: BLE001 - her işlem hatası raporlanmalı
            failed = True
            msg = str(e) or e.__class__.__name__
            results.append({"index": idx, "op": name, "ok": False, "message": msg})
            emit(f"[{idx + 1}/{total}] HATA {name}: {msg}")
        else:
            results.append({"index": idx, "op": name, "ok": True, "message": message})
            first, *rest = message.splitlines()
            emit(f"[{idx + 1}/{total}] OK {name}: {first}")
            for line in rest[:8]:
                emit(f"    {line}")
    result = {"ok": not failed, "results": results}
    return result, 0 if not failed else 1


def _emit_marker(result: dict[str, Any]) -> None:
    print(MARKER + json.dumps(result, ensure_ascii=True, separators=(",", ":")), flush=True)


def main() -> int:
    for stream in (sys.stdout, sys.stderr):
        with contextlib.suppress(Exception):
            stream.reconfigure(encoding="utf-8", errors="replace")  # type: ignore[attr-defined]
    if os.geteuid() != 0:
        msg = "Bu yardımcı yalnızca root olarak (pkexec ile) çalıştırılabilir."
        print(msg)
        _emit_marker({"ok": False, "error": msg, "results": []})
        return 2
    try:
        raw = sys.stdin.buffer.read(MAX_REQUEST_BYTES + 1)
    except Exception as e:  # noqa: BLE001
        print(f"İstek okunamadı: {e}")
        _emit_marker({"ok": False, "error": "İstek okunamadı.", "results": []})
        return 2
    if len(raw) > MAX_REQUEST_BYTES:
        print("İstek çok büyük.")
        _emit_marker({"ok": False, "error": "İstek boyutu sınırı aşıldı.", "results": []})
        return 2
    try:
        request = json.loads(raw.decode("utf-8"))
    except (UnicodeDecodeError, ValueError) as e:
        print(f"Geçersiz JSON: {e}")
        _emit_marker({"ok": False, "error": "İstek geçerli JSON değil.", "results": []})
        return 2
    result, code = execute_request(request, emit=lambda s: print(s, flush=True))
    if "error" in result:
        print(f"HATA: {result['error']}")
    _emit_marker(result)
    return code


if __name__ == "__main__":
    sys.exit(main())
