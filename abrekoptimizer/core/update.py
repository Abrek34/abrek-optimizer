"""GitHub Releases tabanlı isteğe bağlı (opt-in) güncelleme denetimi.

Varsayılan olarak kapalıdır; kullanıcı ayarlardan açana kadar hiçbir ağ
isteği yapılmaz. Ağ erişimi yalnızca GitHub API'sine yöneliktir.
"""
from __future__ import annotations

import contextlib
import json
import re
import time
import urllib.error
import urllib.request
from dataclasses import dataclass
from typing import Any

from abrekoptimizer import __version__, i18n

GITHUB_REPO = "Abrek34/abrek-optimizer"
RELEASES_API = f"https://api.github.com/repos/{GITHUB_REPO}/releases/latest"
RELEASES_PAGE = f"https://github.com/{GITHUB_REPO}/releases"
CHECK_INTERVAL_S = 24 * 3600
SETTINGS_FILENAME = "settings.json"


class UpdateCheckError(RuntimeError):
    """Güncelleme denetimi başarısız oldu (ağ / API hatası)."""


@dataclass
class UpdateInfo:
    version: str
    tag: str
    url: str = RELEASES_PAGE
    name: str = ""
    notes: str = ""
    published_at: str = ""

    def to_dict(self) -> dict[str, Any]:
        return {
            "version": self.version,
            "tag": self.tag,
            "url": self.url,
            "name": self.name,
            "notes": self.notes,
            "published_at": self.published_at,
        }

    @classmethod
    def from_dict(cls, data: dict[str, Any]) -> UpdateInfo:
        return cls(
            version=str(data.get("version", "")),
            tag=str(data.get("tag", "")),
            url=str(data.get("url", RELEASES_PAGE)),
            name=str(data.get("name", "")),
            notes=str(data.get("notes", "")),
            published_at=str(data.get("published_at", "")),
        )


# ---------------------------------------------------------------------------
# Ayarlar
# ---------------------------------------------------------------------------

def _settings_path():
    return i18n.CONFIG_DIR / SETTINGS_FILENAME


def load_settings() -> dict[str, Any]:
    try:
        data = json.loads(_settings_path().read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return {}
    return data if isinstance(data, dict) else {}


def save_settings(data: dict[str, Any]) -> None:
    path = _settings_path()
    with contextlib.suppress(OSError):
        path.parent.mkdir(parents=True, exist_ok=True)
        tmp = path.with_suffix(".tmp")
        tmp.write_text(json.dumps(data, ensure_ascii=False, indent=2), encoding="utf-8")
        tmp.replace(path)


def update_check_enabled() -> bool:
    return bool(load_settings().get("update_check_enabled", False))


def set_update_check_enabled(enabled: bool) -> None:
    data = load_settings()
    data["update_check_enabled"] = bool(enabled)
    save_settings(data)


def should_auto_check(now: float | None = None) -> bool:
    """Açık mı ve son denetimden 24 saat geçti mi?"""
    if not update_check_enabled():
        return False
    data = load_settings()
    last = data.get("last_update_check")
    if not isinstance(last, (int, float)):
        return True
    return ((now if now is not None else time.time()) - last) >= CHECK_INTERVAL_S


def record_update_result(*, checked_at: float | None = None, info: UpdateInfo | None = None) -> None:
    data = load_settings()
    data["last_update_check"] = checked_at if checked_at is not None else time.time()
    data["last_update_info"] = info.to_dict() if info is not None else None
    save_settings(data)


def cached_update_info() -> UpdateInfo | None:
    raw = load_settings().get("last_update_info")
    if not isinstance(raw, dict) or not raw.get("tag"):
        return None
    return UpdateInfo.from_dict(raw)


# ---------------------------------------------------------------------------
# Sürüm karşılaştırma
# ---------------------------------------------------------------------------

def parse_version(text: str) -> tuple[int, ...]:
    """'v0.5.0' / '0.5.0-beta.1' → (0, 5, 0). Ön ek/sonek yok sayılır."""
    m = re.match(r"\s*[vV]?(\d+(?:\.\d+)*)", str(text or ""))
    if not m:
        return (0,)
    return tuple(int(part) for part in m.group(1).split("."))


def is_newer(remote: str, current: str = __version__) -> bool:
    """Uzak sürüm mevcut sürümden yeni mi? (0.10 > 0.9 doğru çalışır)"""
    r, c = parse_version(remote), parse_version(current)
    n = max(len(r), len(c))
    r += (0,) * (n - len(r))
    c += (0,) * (n - len(c))
    return r > c


# ---------------------------------------------------------------------------
# GitHub API
# ---------------------------------------------------------------------------

def fetch_latest_release(timeout: float = 6.0) -> UpdateInfo:
    req = urllib.request.Request(
        RELEASES_API,
        headers={
            "User-Agent": f"AbrekOptimizer/{__version__}",
            "Accept": "application/vnd.github+json",
        },
    )
    try:
        with urllib.request.urlopen(req, timeout=timeout) as resp:  # noqa: S310 - sabit https URL
            raw = resp.read(1_000_000)
    except urllib.error.HTTPError as e:
        raise UpdateCheckError(f"GitHub API HTTP {e.code}") from e
    except urllib.error.URLError as e:
        raise UpdateCheckError(f"Ağ hatası: {e.reason}") from e
    except OSError as e:
        raise UpdateCheckError(f"Ağ hatası: {e}") from e
    try:
        data = json.loads(raw.decode("utf-8"))
    except (ValueError, UnicodeDecodeError) as e:
        raise UpdateCheckError("GitHub yanıtı geçerli JSON değil.") from e
    if not isinstance(data, dict):
        raise UpdateCheckError("Beklenmeyen GitHub yanıtı.")
    tag = str(data.get("tag_name") or "").strip()
    if not tag:
        raise UpdateCheckError("Sürüm etiketi bulunamadı.")
    version = tag.lstrip("vV")
    html_url = str(data.get("html_url") or RELEASES_PAGE)
    body = str(data.get("body") or "")
    return UpdateInfo(
        version=version,
        tag=tag,
        url=html_url,
        name=str(data.get("name") or tag),
        notes=body[:4000],
        published_at=str(data.get("published_at") or ""),
    )


def check_for_update(
    current: str = __version__, *, timeout: float = 6.0, record: bool = True,
) -> tuple[UpdateInfo | None, UpdateInfo]:
    """En son sürümü denetler. (yeni_sürüm_varsa_Info, en_son_Info) döner.

    ``record=True`` ise son denetim zamanı/sonucu ayarlara yazılır.
    """
    latest = fetch_latest_release(timeout=timeout)
    newer = latest if is_newer(latest.version, current) else None
    if record:
        record_update_result(info=newer, checked_at=time.time())
    return newer, latest
