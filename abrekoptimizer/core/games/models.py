"""Oyun profilleri veri modelleri."""
from __future__ import annotations

from dataclasses import dataclass, field

# Donanım kademeleri (grafik tablosu filtreleri)
TIER_LABELS: dict[str, str] = {
    "all": "Tümü",
    "low": "6 GB VRAM",
    "mid": "8 GB VRAM",
    "high": "12 GB+ VRAM",
}

MODE_LABELS: dict[str, str] = {
    "native": "Yerel Linux",
    "proton": "Proton",
    "either": "Yerel / Proton",
}


@dataclass(frozen=True)
class LaunchConfig:
    """Yapılandırılmış Steam başlatma seçenekleri."""

    env: tuple[tuple[str, str], ...] = ()
    wrappers: tuple[str, ...] = ()
    game_args: tuple[str, ...] = ()
    gamescope_args: tuple[str, ...] = ("-f",)
    abrek_wrap: bool = False  # abrek-optimizer --game <appid> sarmalayıcısı


@dataclass(frozen=True)
class LaunchPreset:
    """Hazır başlatma seçeneği reçetesi."""

    label: str
    description: str
    options: str


@dataclass(frozen=True)
class GraphicsSetting:
    """Oyun içi grafik ayarı önerisi."""

    setting: str
    value: str
    why: str
    tier: str = "all"  # all | low | mid | high


@dataclass(frozen=True)
class GameProfile:
    """Tek bir oyun için küratörlü performans profili."""

    id: str
    name: str
    steam_appid: int
    mode: str  # native | proton | either
    accent: str
    summary: str
    tags: tuple[str, ...] = ()
    tweak_ids: tuple[str, ...] = ()
    launch: LaunchConfig = field(default_factory=LaunchConfig)
    launch_presets: tuple[LaunchPreset, ...] = ()
    graphics: tuple[GraphicsSetting, ...] = ()
    tips: tuple[str, ...] = ()
    known_issues: tuple[str, ...] = ()
    proton_notes: str = ""
    # (steamapps altındaki göreli klasör şablonu, dosya glob'u) — ek shader cache konumları
    cache_extra: tuple[tuple[str, str], ...] = ()
    # (başlık, URL) kaynaklar
    sources: tuple[tuple[str, str], ...] = ()

    @property
    def launch_options(self) -> str:
        """Önerilen birincil başlatma seçenekleri (LaunchConfig'ten üretilir)."""
        from .launch import build_launch_options

        return build_launch_options(self.launch, appid=self.steam_appid)

    @property
    def mode_label(self) -> str:
        return MODE_LABELS.get(self.mode, self.mode)
