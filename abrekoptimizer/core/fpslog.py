"""MangoHud CSV log analizi ve önce/sonra FPS karşılaştırması.

MangoHud'un ``--log`` / ``log_interval`` çıktısı tipik olarak şu sütunları içerir::

    fps,frametime,cpu_load,gpu_load,gpu_core_clock,gpu_mem_clock,gpu_vram_used,gpu_power,ram_used,elapsed

Sütun sırası ve ek sütunlar sürüme göre değişebilir; başlık satırındaki
``fps`` sütunu (ve varsa ``frametime``) esas alınır. Ayırıcı virgül veya
noktalı virgül olabilir.
"""
from __future__ import annotations

import contextlib
import csv
import io
import math
import os
import time
from dataclasses import dataclass
from pathlib import Path


class FpsLogError(ValueError):
    """MangoHud log dosyası okunamadı / biçim tanınmadı."""


@dataclass
class FpsStats:
    """Tek bir MangoHud logundan çıkarılan özet istatistikler."""

    source: str = ""
    samples: int = 0
    duration_s: float = 0.0
    avg_fps: float = 0.0
    min_fps: float = 0.0
    max_fps: float = 0.0
    low_1_fps: float = 0.0
    avg_frametime_ms: float = 0.0
    gpu_load: float | None = None
    cpu_load: float | None = None
    mtime: float = 0.0

    @property
    def has_data(self) -> bool:
        return self.samples > 0


@dataclass
class FpsComparison:
    """İki log arasındaki karşılaştırma."""

    before: FpsStats
    after: FpsStats

    @property
    def avg_delta(self) -> float:
        return self.after.avg_fps - self.before.avg_fps

    @property
    def avg_pct(self) -> float:
        return _pct(self.before.avg_fps, self.after.avg_fps)

    @property
    def low_delta(self) -> float:
        return self.after.low_1_fps - self.before.low_1_fps

    @property
    def low_pct(self) -> float:
        return _pct(self.before.low_1_fps, self.after.low_1_fps)

    @property
    def min_delta(self) -> float:
        return self.after.min_fps - self.before.min_fps

    @property
    def min_pct(self) -> float:
        return _pct(self.before.min_fps, self.after.min_fps)

    @property
    def verdict(self) -> str:
        """Kısa Türkçe sonuç değerlendirmesi."""
        if self.avg_pct >= 3.0 and self.low_pct >= 3.0:
            return "belirgin kazanç"
        if self.avg_pct >= 1.0 or self.low_pct >= 3.0:
            return "küçük kazanç"
        if self.avg_pct <= -3.0 or self.low_pct <= -3.0:
            return "gerileme"
        return "fark yok / ölçüm gürültüsü"


def _pct(before: float, after: float) -> float:
    if before <= 0:
        return 0.0
    return (after - before) / before * 100.0


def _parse_float(text: str, decimal_comma: bool = False) -> float | None:
    s = (text or "").strip().strip('"')
    if not s:
        return None
    if decimal_comma and "," in s and "." not in s:
        s = s.replace(",", ".")
    try:
        val = float(s)
    except ValueError:
        return None
    if not math.isfinite(val):
        return None
    return val


def _detect_delimiter(header: str) -> str:
    if ";" in header and header.count(";") >= header.count(","):
        return ";"
    if "\t" in header and header.count("\t") > header.count(","):
        return "\t"
    return ","


def _find_header(rows: list[str]) -> tuple[int, list[str], str]:
    for idx, line in enumerate(rows[:20]):
        low = line.lower()
        if "fps" not in low:
            continue
        delim = _detect_delimiter(line)
        cells = [c.strip().strip('"').lower() for c in next(csv.reader([line], delimiter=delim))]
        if "fps" in cells:
            return idx, cells, delim
    raise FpsLogError("MangoHud CSV başlık satırı bulunamadı (fps sütunu yok).")


def parse_text(text: str, source: str = "") -> FpsStats:
    """MangoHud CSV içeriğini ayrıştırıp özet istatistik döndürür."""
    if not text or not text.strip():
        raise FpsLogError("Log içeriği boş.")
    # BOM ve CRLF temizliği
    cleaned = text.lstrip("\ufeff").replace("\r\n", "\n").replace("\r", "\n")
    lines = [ln for ln in cleaned.split("\n") if ln.strip()]
    if not lines:
        raise FpsLogError("Log içeriği boş.")
    header_idx, header, delim = _find_header(lines)
    col = {name: i for i, name in enumerate(header)}
    fps_i = col["fps"]
    ft_i = col.get("frametime")
    elapsed_i = col.get("elapsed")
    gpu_i = col.get("gpu_load")
    cpu_i = col.get("cpu_load")
    decimal_comma = delim != ","

    fps_vals: list[float] = []
    ft_vals: list[float] = []
    gpu_vals: list[float] = []
    cpu_vals: list[float] = []
    elapsed_vals: list[float] = []

    reader = csv.reader(io.StringIO("\n".join(lines[header_idx + 1:])), delimiter=delim)
    for row in reader:
        if not row or len(row) <= fps_i:
            continue
        fps = _parse_float(row[fps_i], decimal_comma)
        if fps is None or fps <= 0:
            continue
        fps_vals.append(fps)
        if ft_i is not None and ft_i < len(row):
            ft = _parse_float(row[ft_i], decimal_comma)
            if ft is not None and ft > 0:
                ft_vals.append(ft)
        if gpu_i is not None and gpu_i < len(row):
            v = _parse_float(row[gpu_i], decimal_comma)
            if v is not None and v >= 0:
                gpu_vals.append(v)
        if cpu_i is not None and cpu_i < len(row):
            v = _parse_float(row[cpu_i], decimal_comma)
            if v is not None and v >= 0:
                cpu_vals.append(v)
        if elapsed_i is not None and elapsed_i < len(row):
            v = _parse_float(row[elapsed_i], decimal_comma)
            if v is not None:
                elapsed_vals.append(v)

    if not fps_vals:
        raise FpsLogError("Logda geçerli fps örneği bulunamadı.")

    n = len(fps_vals)
    avg_fps = sum(fps_vals) / n
    min_fps = min(fps_vals)
    max_fps = max(fps_vals)

    # 1% low: frametime varsa en yavaş %1 karelerin ortalama süresinden hesapla;
    # yoksa en düşük %1 fps örneğinin ortalaması.
    k = max(1, (n + 99) // 100)  # ceil(n * 0.01)
    if ft_vals and len(ft_vals) == n:
        slowest = sorted(ft_vals, reverse=True)[:k]
        avg_ft = sum(slowest) / len(slowest)
        low_1 = 1000.0 / avg_ft if avg_ft > 0 else min_fps
        avg_ft_all = sum(ft_vals) / n
        duration = sum(ft_vals) / 1000.0
    else:
        low_1 = sum(sorted(fps_vals)[:k]) / k
        avg_ft_all = (1000.0 / avg_fps) if avg_fps > 0 else 0.0
        if len(elapsed_vals) >= 2 and elapsed_vals[-1] >= elapsed_vals[0]:
            duration = elapsed_vals[-1] - elapsed_vals[0]
        else:
            duration = 0.0

    st = FpsStats(
        source=source,
        samples=n,
        duration_s=duration,
        avg_fps=avg_fps,
        min_fps=min_fps,
        max_fps=max_fps,
        low_1_fps=low_1,
        avg_frametime_ms=avg_ft_all,
    )
    if gpu_vals:
        st.gpu_load = sum(gpu_vals) / len(gpu_vals)
    if cpu_vals:
        st.cpu_load = sum(cpu_vals) / len(cpu_vals)
    return st


def parse_file(path: str | os.PathLike[str]) -> FpsStats:
    """MangoHud CSV dosyasını ayrıştırır."""
    p = Path(path)
    try:
        text = p.read_text(encoding="utf-8", errors="replace")
        mtime = p.stat().st_mtime
    except OSError as e:
        raise FpsLogError(f"Log dosyası okunamadı: {e}") from e
    stats = parse_text(text, source=str(p))
    stats.mtime = mtime
    return stats


def compare(before: FpsStats, after: FpsStats) -> FpsComparison:
    """İki log istatistiğini karşılaştırır."""
    if not before.has_data or not after.has_data:
        raise FpsLogError("Karşılaştırma için iki geçerli log gerekli.")
    return FpsComparison(before=before, after=after)


def format_stats(st: FpsStats) -> str:
    return (
        f"Ortalama: {st.avg_fps:.1f} FPS | 1% low: {st.low_1_fps:.1f} FPS | "
        f"Min: {st.min_fps:.1f} | Maks: {st.max_fps:.1f} | "
        f"Örnek: {st.samples} | Süre: {st.duration_s:.1f} sn"
    )


def format_comparison(cmp: FpsComparison) -> str:
    def sign(v: float) -> str:
        return f"{v:+.1f}"
    lines = [
        f"Ortalama FPS: {cmp.before.avg_fps:.1f} → {cmp.after.avg_fps:.1f} "
        f"({sign(cmp.avg_delta)}, {cmp.avg_pct:+.1f}%)",
        f"1% low FPS:   {cmp.before.low_1_fps:.1f} → {cmp.after.low_1_fps:.1f} "
        f"({sign(cmp.low_delta)}, {cmp.low_pct:+.1f}%)",
        f"Min FPS:      {cmp.before.min_fps:.1f} → {cmp.after.min_fps:.1f} "
        f"({sign(cmp.min_delta)}, {cmp.min_pct:+.1f}%)",
        f"Sonuç: {cmp.verdict}",
    ]
    return "\n".join(lines)


def log_directories() -> list[Path]:
    """MangoHud loglarının aranacağı olağan dizinler."""
    dirs: list[Path] = []
    env_dir = os.environ.get("MANGOHUD_LOG_DIR", "").strip()
    if env_dir:
        dirs.append(Path(env_dir).expanduser())
    xdg_config = Path(os.environ.get("XDG_CONFIG_HOME") or (Path.home() / ".config"))
    xdg_data = Path(os.environ.get("XDG_DATA_HOME") or (Path.home() / ".local" / "share"))
    dirs.extend([
        xdg_config / "MangoHud",
        xdg_data / "MangoHud",
        Path.home() / "MangoHud",
        Path.home() / "Downloads",
    ])
    # yinelenenleri at, yalnızca var olanları döndür
    out: list[Path] = []
    seen: set[str] = set()
    for d in dirs:
        with contextlib.suppress(OSError):
            key = str(d.resolve())
            if key in seen or not d.is_dir():
                continue
            seen.add(key)
            out.append(d)
    return out


def find_logs() -> list[Path]:
    """Olağan dizinlerdeki MangoHud CSV loglarını (en yeni önce) döndürür."""
    found: dict[str, Path] = {}
    for d in log_directories():
        with contextlib.suppress(OSError):
            for p in d.glob("*.csv"):
                with contextlib.suppress(OSError):
                    if p.is_file():
                        found[str(p.resolve())] = p
    logs = list(found.values())
    logs.sort(key=lambda p: _safe_mtime(p), reverse=True)
    return logs[:200]


def _safe_mtime(p: Path) -> float:
    try:
        return p.stat().st_mtime
    except OSError:
        return 0.0


def is_mangohud_log(path: str | os.PathLike[str]) -> bool:
    """Dosya MangoHud CSV logu gibi görünüyor mu (hızlı başlık kontrolü)?"""
    try:
        with open(path, encoding="utf-8", errors="replace") as f:
            head = f.readline().lower()
    except OSError:
        return False
    return "fps" in head and ("frametime" in head or "gpu_load" in head or "cpu_load" in head)


def format_log_time(mtime: float) -> str:
    if mtime <= 0:
        return "—"
    return time.strftime("%Y-%m-%d %H:%M", time.localtime(mtime))
