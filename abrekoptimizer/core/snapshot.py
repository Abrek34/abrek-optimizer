"""Sistem durumu anlık görüntüsü (snapshot) ve geri yükleme.

Optimizasyon uygulamadan önce mevcut ayarları kaydeder; geri yükleme
komutları üreterek kullanıcıyı uygulama öncesi duruma döndürür.

Kaydedilen alanlar:
  - CPU governor, EPP, güç profili (PPD)
  - Swappiness, THP, vm.max_map_count
  - TCP congestion control, default qdisc
  - scx scheduler (çalışan)
  - AMD GPU performans seviyesi (okunabiliyorsa)
  - KWin AllowTearing, LatencyPolicy (KDE ise)
  - Abrek sysctl konfigürasyonu (içerik)
  - zram durumu (aktif/pasif)

Ayrıca otomatik snapshot, "son işlemi geri al" kaydı ve önce/sonra farkı
hesaplama yardımcılarını içerir.
"""
from __future__ import annotations

import contextlib
import json
import os
import shlex
import subprocess
import time
from dataclasses import asdict, dataclass, field
from pathlib import Path
from typing import Any

from abrekoptimizer.core import gameopt as go

_STATE_DIR = Path(os.environ.get("XDG_STATE_HOME") or Path.home() / ".local/state") / "abrek"
SNAPSHOT_DIR = _STATE_DIR / "snapshots"
LAST_OPERATION_FILE = _STATE_DIR / "last_operation.json"
AUTO_KEEP = 15

# Geri yükleme kategorileri (kısmi geri yükleme için)
RESTORE_CATEGORIES: tuple[str, ...] = (
    "governor", "epp", "power_profile", "swappiness", "thp",
    "max_map_count", "tcp", "amd_gpu", "x3d", "scx", "kwin", "sysctl_conf",
)


@dataclass
class SystemSnapshot:
    """Uygulama öncesi sistem durumunu temsil eder."""
    name: str
    created_at: float = field(default_factory=time.time)
    # CPU & güç
    cpu_governor: str = ""
    epp: str = ""
    power_profile: str = ""
    # Bellek
    swappiness: int = 60
    thp: str = "madvise"
    vm_max_map_count: int = 65530
    # Ağ
    tcp_cc: str = "cubic"
    tcp_qdisc: str = "fq_codel"
    # Scheduler
    scx_running: str = ""
    # GPU / KWin
    amd_gpu_level: str = ""
    x3d_mode: str = ""
    x3d_path: str = ""
    kwin_allow_tearing: str = ""
    kwin_latency_policy: str = ""
    # sysctl abrek config
    abrek_sysctl_conf: str = ""
    abrek_sysctl_bak: str = ""
    # zram
    zram_active: bool = False
    # meta
    kernel: str = ""
    notes: str = ""

    def to_dict(self) -> dict[str, Any]:
        return asdict(self)

    @classmethod
    def from_dict(cls, data: dict[str, Any]) -> SystemSnapshot:
        fields = set(cls.__dataclass_fields__)
        return cls(**{k: v for k, v in data.items() if k in fields})


def _snapshot_path(name: str) -> Path:
    safe = "".join(c if c.isalnum() or c in "-_" else "_" for c in name)
    return SNAPSHOT_DIR / f"{safe}.json"


def _read_kwin_value(key: str) -> str:
    try:
        kwc = "kreadconfig6" if __import__("shutil").which("kreadconfig6") else "kreadconfig5"
        r = subprocess.run(
            [kwc, "--file", "kwinrc", "--group", "Compositing", "--key", key],
            capture_output=True, text=True, timeout=3,
        )
        return r.stdout.strip()
    except (OSError, subprocess.SubprocessError):
        return ""


def capture(name: str = "", notes: str = "") -> SystemSnapshot:
    """Mevcut sistem durumunu yakala ve diske kaydet. name boşsa zaman damgası kullan."""
    if not name:
        name = time.strftime("snapshot_%Y%m%d_%H%M%S")
    st = go.read_status()
    snap = SystemSnapshot(
        name=name,
        notes=notes,
        cpu_governor=st.cpu_governor,
        epp=st.epp,
        power_profile=st.power_profile,
        swappiness=st.swappiness,
        thp=st.thp,
        vm_max_map_count=st.vm_max_map_count,
        tcp_cc=st.tcp_cc,
        tcp_qdisc=st.tcp_qdisc,
        scx_running=st.scx_running,
        amd_gpu_level=getattr(st, "amd_gpu_level", ""),
        x3d_mode=getattr(st, "amd_x3d_mode", ""),
        x3d_path=getattr(st, "amd_x3d_path", ""),
        kernel=st.kernel,
        zram_active=st.zram_active,
    )
    # KWin ayarlarını oku (varsa)
    snap.kwin_allow_tearing = _read_kwin_value("AllowTearing")
    snap.kwin_latency_policy = _read_kwin_value("LatencyPolicy")

    # Abrek sysctl config içeriğini kaydet
    conf = Path("/etc/sysctl.d/99-abrekoptimizer.conf")
    bak = Path("/etc/sysctl.d/99-abrekoptimizer.bak")
    with contextlib.suppress(OSError):
        snap.abrek_sysctl_conf = conf.read_text() if conf.exists() else ""
    with contextlib.suppress(OSError):
        snap.abrek_sysctl_bak = bak.read_text() if bak.exists() else ""

    save(snap)
    return snap


def _unique_auto_name(prefix: str = "auto") -> str:
    base = time.strftime(f"{prefix}_%Y%m%d_%H%M%S")
    name = base
    n = 2
    while _snapshot_path(name).exists():
        name = f"{base}_{n}"
        n += 1
    return name


def prune_auto(keep: int = AUTO_KEEP) -> list[str]:
    """En yeni ``keep`` otomatik snapshot dışındakileri siler; silinen adları döner."""
    if keep < 0:
        return []
    autos = [s for s in list_snapshots() if s.name.startswith("auto_")]
    removed: list[str] = []
    for s in autos[keep:]:
        if delete(s.name):
            removed.append(s.name)
    return removed


def capture_auto(description: str = "") -> SystemSnapshot:
    """İşlem öncesi otomatik snapshot alır ve eski otomatikleri budar."""
    notes = f"Otomatik snapshot: {description}" if description else "Otomatik snapshot"
    snap = capture(name=_unique_auto_name("auto"), notes=notes)
    prune_auto()
    return snap


def save(snap: SystemSnapshot) -> Path:
    """Snapshot'ı diske kaydet."""
    SNAPSHOT_DIR.mkdir(parents=True, exist_ok=True)
    path = _snapshot_path(snap.name)
    path.write_text(json.dumps(snap.to_dict(), ensure_ascii=False, indent=2), encoding="utf-8")
    return path


def load(name: str) -> SystemSnapshot | None:
    """İsme göre snapshot yükle."""
    path = _snapshot_path(name)
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
        return SystemSnapshot.from_dict(data)
    except (OSError, ValueError, TypeError):
        return None


def list_snapshots() -> list[SystemSnapshot]:
    """Mevcut snapshot'ları (en yeni önce) döner."""
    if not SNAPSHOT_DIR.exists():
        return []
    out: list[SystemSnapshot] = []
    for p in sorted(SNAPSHOT_DIR.glob("*.json"), key=lambda x: x.stat().st_mtime, reverse=True):
        try:
            data = json.loads(p.read_text(encoding="utf-8"))
            out.append(SystemSnapshot.from_dict(data))
        except (OSError, ValueError, TypeError):
            continue
    return out


def delete(name: str) -> bool:
    """Snapshot dosyasını sil."""
    path = _snapshot_path(name)
    try:
        if path.exists():
            path.unlink()
            return True
    except OSError:
        pass
    return False


# ---------------------------------------------------------------------------
# "Son işlemi geri al" durumu
# ---------------------------------------------------------------------------

def set_last_operation(snapshot_name: str, description: str = "") -> None:
    """Son değişiklik öncesi alınan snapshot'ı geri alma için kaydeder."""
    try:
        LAST_OPERATION_FILE.parent.mkdir(parents=True, exist_ok=True)
        LAST_OPERATION_FILE.write_text(
            json.dumps({
                "snapshot": snapshot_name,
                "description": description,
                "ts": time.time(),
            }, ensure_ascii=False),
            encoding="utf-8",
        )
    except OSError:
        pass


def get_last_operation() -> dict[str, Any] | None:
    """Kayıtlı son işlemi döner; snapshot hâlâ mevcut değilse None."""
    try:
        data = json.loads(LAST_OPERATION_FILE.read_text(encoding="utf-8"))
    except (OSError, ValueError, TypeError):
        return None
    if not isinstance(data, dict):
        return None
    name = data.get("snapshot")
    if not isinstance(name, str) or not name or load(name) is None:
        return None
    return data


def clear_last_operation() -> None:
    with contextlib.suppress(OSError):
        LAST_OPERATION_FILE.unlink()


# ---------------------------------------------------------------------------
# Önce / sonra farkı
# ---------------------------------------------------------------------------

@dataclass(frozen=True)
class DiffItem:
    key: str
    label: str
    before: str
    after: str


_DIFF_FIELDS: tuple[tuple[str, str], ...] = (
    ("cpu_governor", "CPU governor"),
    ("epp", "AMD EPP"),
    ("power_profile", "Güç profili (PPD)"),
    ("swappiness", "Swappiness"),
    ("thp", "Transparent Hugepage"),
    ("vm_max_map_count", "vm.max_map_count"),
    ("tcp_cc", "TCP congestion"),
    ("tcp_qdisc", "TCP qdisc"),
    ("scx_running", "SCX scheduler"),
    ("amd_gpu_level", "AMD GPU performans seviyesi"),
    ("x3d_mode", "AMD 3D V-Cache"),
    ("kwin_allow_tearing", "KWin AllowTearing"),
    ("kwin_latency_policy", "KWin LatencyPolicy"),
    ("zram_active", "zram"),
)


def _diff_value(key: str, value: Any) -> str:
    if key == "zram_active":
        return "aktif" if value else "kapalı"
    if key == "scx_running":
        return go.scx_basename(str(value or "")) or "kapalı"
    if key == "amd_gpu_level":
        return str(value or "") or "bilinmiyor"
    if key == "kwin_allow_tearing":
        s = str(value or "").strip().lower()
        if s in ("true", "false"):
            return s
        return "bilinmiyor"
    return str(value if value is not None else "")


def snapshot_from_status(st: go.Status, name: str = "_status") -> SystemSnapshot:
    """Status nesnesini karşılaştırma için hafif bir snapshot'a çevirir."""
    return SystemSnapshot(
        name=name,
        cpu_governor=st.cpu_governor,
        epp=st.epp,
        power_profile=st.power_profile,
        swappiness=st.swappiness,
        thp=st.thp,
        vm_max_map_count=st.vm_max_map_count,
        tcp_cc=st.tcp_cc,
        tcp_qdisc=st.tcp_qdisc,
        scx_running=st.scx_running,
        amd_gpu_level=getattr(st, "amd_gpu_level", ""),
        x3d_mode=getattr(st, "amd_x3d_mode", ""),
        x3d_path=getattr(st, "amd_x3d_path", ""),
        zram_active=st.zram_active,
    )


def diff_snapshots(before: SystemSnapshot, after: SystemSnapshot) -> list[DiffItem]:
    """İki snapshot arasındaki anlamlı değişiklikleri döner."""
    out: list[DiffItem] = []
    for key, label in _DIFF_FIELDS:
        a = _diff_value(key, getattr(before, key, ""))
        b = _diff_value(key, getattr(after, key, ""))
        if a != b:
            out.append(DiffItem(key=key, label=label, before=a, after=b))
    return out


def diff_from_status(before: SystemSnapshot, st: go.Status) -> list[DiffItem]:
    """Snapshot ile yeni okunan sistem durumu arasındaki farkı döner."""
    return diff_snapshots(before, snapshot_from_status(st))


def format_diff(items: list[DiffItem]) -> str:
    return "\n".join(f"{it.label}: {it.before} → {it.after}" for it in items)


# ---------------------------------------------------------------------------
# Geri yükleme komutları
# ---------------------------------------------------------------------------

def restore_commands(
    snap: SystemSnapshot, include: set[str] | tuple[str, ...] | None = None,
) -> list[list[str]]:
    """Snapshot'tan geri yükleme komutları üret.

    ``include`` verilirse yalnızca o kategoriler üretilir (oyun sarmalayıcısının
    oturum sonu geri yüklemesi gibi kısmi geri yüklemeler için). Komutlar
    ``Command`` nesneleridir; ayrıcalıklı olanlar ``.ops`` taşır.
    """
    cats = set(RESTORE_CATEGORIES) if include is None else set(include)
    cmds: list[list[str]] = []

    # CPU governor
    if "governor" in cats and snap.cpu_governor:
        cmds.append(go.cmd_set_governor(snap.cpu_governor))

    # EPP
    if "epp" in cats and snap.epp:
        cmds.append(go.cmd_set_epp(snap.epp))

    # Power profile
    if "power_profile" in cats and snap.power_profile:
        cmds.append(go.cmd_power_profile(snap.power_profile))

    # Swappiness
    if "swappiness" in cats:
        cmds.append(go.cmd_set_swappiness(snap.swappiness, persist=True))

    # THP
    if "thp" in cats and snap.thp:
        cmds.append(go.cmd_set_thp(snap.thp))

    # vm.max_map_count (kaydedilen değer varsa her zaman geri yükle)
    if "max_map_count" in cats and snap.vm_max_map_count:
        cmds.append(go.cmd_sysctl({"vm.max_map_count": str(snap.vm_max_map_count)}, persist=True))

    # TCP congestion + qdisc
    if "tcp" in cats and snap.tcp_cc and (snap.tcp_cc != "bbr" or snap.tcp_qdisc != "fq"):
        cmds.append(go.cmd_sysctl(
            {"net.ipv4.tcp_congestion_control": snap.tcp_cc,
             "net.core.default_qdisc": snap.tcp_qdisc},
            persist=True,
        ))

    # AMD GPU performans seviyesi
    if "amd_gpu" in cats and snap.amd_gpu_level:
        with contextlib.suppress(ValueError):
            cmds.append(go.cmd_amd_gpu_perf_level(snap.amd_gpu_level))

    # AMD 3D V-Cache
    if "x3d" in cats and snap.x3d_mode:
        with contextlib.suppress(ValueError):
            cmds.append(go.cmd_amd_x3d_mode(snap.x3d_mode, snap.x3d_path))

    # scx scheduler geri yükleme — sürüm ekli adı ("bpfland_1.1.4_...") normalize et
    if "scx" in cats:
        if snap.scx_running:
            base = go.scx_basename(snap.scx_running)
            if base:
                cmds.append(go.cmd_scx_set_scheduler(f"scx_{base}", "gaming"))
            else:
                cmds.append(go.cmd_scx_stop())
        else:
            cmds.append(go.cmd_scx_stop())

    # KWin AllowTearing
    if "kwin" in cats and snap.kwin_allow_tearing:
        val = snap.kwin_allow_tearing.lower() == "true"
        cmds.append(go.cmd_kwin_allow_tearing(val))

    # KWin LatencyPolicy
    if "kwin" in cats and snap.kwin_latency_policy:
        with contextlib.suppress(ValueError):
            cmds.append(go.cmd_kwin_latency_policy(snap.kwin_latency_policy))

    # Abrek sysctl config geri yükle — snapshot'ta dosya yoksa (ikisi de boşsa)
    # sonradan oluşturulmuş Abrek sysctl dosyalarını kaldır; böylece persist'li
    # swappiness/tcp/max_map_count geri yüklemeleri dosya bırakmaz.
    if "sysctl_conf" in cats:
        # Görüntüleme/terminal geri dönüşü için shell betiği; yardımcı yolu ops ile çalışır.
        restore_script = "sudo rm -f /etc/sysctl.d/99-abrekoptimizer.conf /etc/sysctl.d/99-abrekoptimizer.bak\n"
        if snap.abrek_sysctl_conf:
            restore_script += f"printf '%s' {shlex.quote(snap.abrek_sysctl_conf)} | sudo tee /etc/sysctl.d/99-abrekoptimizer.conf >/dev/null\n"
        if snap.abrek_sysctl_bak:
            restore_script += f"printf '%s' {shlex.quote(snap.abrek_sysctl_bak)} | sudo tee /etc/sysctl.d/99-abrekoptimizer.bak >/dev/null\n"
        if snap.abrek_sysctl_conf or snap.abrek_sysctl_bak:
            restore_script += "sudo sysctl --system >/dev/null 2>&1 || true\n"
        from abrekoptimizer.core.privops import Command
        cmds.append(Command(
            ["bash", "-lc", restore_script],
            ops=[{
                "op": "sysctl_restore_files",
                "conf": snap.abrek_sysctl_conf or None,
                "bak": snap.abrek_sysctl_bak or None,
            }],
        ))

    return cmds


def _restore_label(cmd: list[str]) -> str:
    ops = getattr(cmd, "ops", None) or []
    if ops:
        op = ops[0].get("op", "")
        values = ops[0].get("values") or {}
        if op == "sysctl":
            if "vm.swappiness" in values:
                return "Swappiness"
            if "vm.max_map_count" in values:
                return "vm.max_map_count"
            if "net.ipv4.tcp_congestion_control" in values:
                return "TCP BBR + qdisc"
        return {
            "governor": "CPU governor",
            "epp": "AMD EPP",
            "sysctl": "sysctl",
            "thp": "Transparent Hugepage",
            "scx_set": "SCX scheduler",
            "scx_stop": "SCX scheduler",
            "amd_gpu_level": "AMD GPU performans seviyesi",
            "x3d": "AMD 3D V-Cache",
            "sysctl_restore_files": "Abrek sysctl dosyaları",
        }.get(op, op or "Ayarlar")
    flat = " ".join(str(c) for c in cmd)
    if "powerprofilesctl" in flat:
        return "Güç profili (PPD)"
    if "kwriteconfig" in flat or "qdbus" in flat:
        return "KWin ayarları"
    return "Ayarlar"


def restore_steps(
    snap: SystemSnapshot, include: set[str] | tuple[str, ...] | None = None,
) -> list[tuple[str, list[str]]]:
    """Geri yükleme komutlarını (etiket, komut) çiftleri olarak döner."""
    return [(_restore_label(c), c) for c in restore_commands(snap, include)]


def restore_command_chain(snap: SystemSnapshot) -> list[str]:
    """Geri yükleme komutlarını tek bir bash zincirine çevir (terminal için)."""
    parts = []
    for cmd in restore_commands(snap):
        parts.append(" ".join(shlex.quote(c) for c in cmd))
    return ["bash", "-lc", " ; ".join(parts)] if parts else ["true"]


def format_snapshot(snap: SystemSnapshot) -> str:
    """Snapshot'ı okunabilir metin olarak formatla."""
    import datetime
    ts = datetime.datetime.fromtimestamp(snap.created_at).strftime("%Y-%m-%d %H:%M:%S")
    lines = [
        f"Snapshot: {snap.name}",
        f"Tarih: {ts}",
        f"Kernel: {snap.kernel}",
        f"Governor: {snap.cpu_governor}",
        f"EPP: {snap.epp or '(yok)'}",
        f"Power profile: {snap.power_profile or '(yok)'}",
        f"Swappiness: {snap.swappiness}",
        f"THP: {snap.thp}",
        f"vm.max_map_count: {snap.vm_max_map_count}",
        f"TCP: {snap.tcp_cc} / {snap.tcp_qdisc}",
        f"SCX: {snap.scx_running or '(kapalı)'}",
        f"zram: {'aktif' if snap.zram_active else 'kapalı'}",
    ]
    if snap.amd_gpu_level:
        lines.append(f"AMD GPU seviyesi: {snap.amd_gpu_level}")
    if snap.x3d_mode:
        lines.append(f"AMD 3D V-Cache: {snap.x3d_mode}")
    if snap.kwin_allow_tearing:
        lines.append(f"KWin AllowTearing: {snap.kwin_allow_tearing}")
    if snap.kwin_latency_policy:
        lines.append(f"KWin LatencyPolicy: {snap.kwin_latency_policy}")
    if snap.notes:
        lines.append(f"Not: {snap.notes}")
    return "\n".join(lines)
