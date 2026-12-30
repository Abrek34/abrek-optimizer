"""Oyun bazlı sistem optimizasyonları — durum-farkında tweak kaydı.

Her tweak:

* ``applicable(st)``: bu makinede/sürümde anlamlı mı? (ör. NVIDIA tweak'i yalnızca NVIDIA'da)
* ``check(st)``: ``True`` = zaten uygun, ``False`` = uygulanmalı, ``None`` = otomatik
  doğrulanamaz (manuel/oturumluk).
* ``commands(st)``: uygulanacak komut listesi (mevcut ``gameopt`` komut üreticileri
  yeniden kullanılır; sudo gerektirenler terminalde çalışır).
"""
from __future__ import annotations

import contextlib
from collections.abc import Callable
from dataclasses import dataclass
from pathlib import Path

from abrekoptimizer.core import gameopt as go

from . import cache
from .models import GameProfile

CheckFn = Callable[[go.Status], bool | None]
CommandsFn = Callable[[go.Status], list[list[str]]]
ApplicableFn = Callable[[go.Status], bool]

STATE_OK = "ok"
STATE_NEEDED = "needed"
STATE_MANUAL = "manual"
STATE_NA = "na"


@dataclass(frozen=True)
class Tweak:
    id: str
    title: str
    description: str
    category: str  # cpu | memory | network | gpu | compositor | audio | tools
    severity: str  # critical | warn | info
    commands_fn: CommandsFn
    check_fn: CheckFn
    applicable_fn: ApplicableFn | None = None

    def applicable(self, st: go.Status) -> bool:
        return True if self.applicable_fn is None else bool(self.applicable_fn(st))

    def check(self, st: go.Status) -> bool | None:
        return self.check_fn(st)

    def commands(self, st: go.Status) -> list[list[str]]:
        return self.commands_fn(st)

    def state(self, st: go.Status) -> str:
        if not self.applicable(st):
            return STATE_NA
        res = self.check(st)
        if res is True:
            return STATE_OK
        if res is False:
            return STATE_NEEDED
        return STATE_MANUAL


# ---------------------------------------------------------------------------
# Yardımcılar
# ---------------------------------------------------------------------------

def _install_cmd(pkgs: list[str]) -> list[list[str]]:
    return [go.install_packages_command(pkgs)]


def _arch_pkg(name: str, lib32: bool = False) -> list[str]:
    """Arch/CachyOS'ta 32-bit karşılığı olan paketler için lib32-* ekler."""
    if lib32 and go.has("pacman"):
        return [name, f"lib32-{name}"]
    return [name]


def _amd_gpu_perf_levels() -> list[str]:
    levels: list[str] = []
    for p in sorted(Path("/sys/class/drm").glob("card*/device/power_dpm_force_performance_level")):
        with contextlib.suppress(OSError):
            levels.append(p.read_text().strip())
    return levels


# ---------------------------------------------------------------------------
# Kontrol ve komut fonksiyonları
# ---------------------------------------------------------------------------

def _check_cpu_governor(st: go.Status) -> bool | None:
    if not st.cpu_governor:
        return None
    return st.cpu_governor == "performance"


def _check_epp(st: go.Status) -> bool:
    return st.epp == "performance"


def _check_bbr(st: go.Status) -> bool | None:
    if not st.tcp_cc:
        return None
    return st.tcp_cc in ("bbr", "bbr3") and st.tcp_qdisc == "fq"


def _check_swappiness(st: go.Status) -> bool:
    if st.zram_active:
        return st.swappiness >= 100
    return st.swappiness <= 30


def _cmd_swappiness(st: go.Status) -> list[list[str]]:
    target = 180 if st.zram_active else 10
    return [go.cmd_set_swappiness(target, persist=True)]


def _check_thp(st: go.Status) -> bool | None:
    if not st.thp:
        return None
    return st.thp != "always"


def _check_amd_gpu(st: go.Status) -> bool | None:
    if st.amd_gpu_level:
        return st.amd_gpu_level == "high"
    levels = _amd_gpu_perf_levels()
    if not levels:
        return None
    return all(level == "high" for level in levels)


def _check_shader_env(st: go.Status) -> bool | None:
    if not st.gpu_vendor:
        return None
    return cache.has_shader_cache_env(st.gpu_vendor)


def _cmd_shader_env(st: go.Status) -> list[list[str]]:
    return [cache.cmd_shader_cache_env(st.gpu_vendor)]


def _cmd_kwin(st: go.Status) -> list[list[str]]:
    cmds = [go.cmd_kwin_allow_tearing(True)]
    if st.kwin_latency_policy != "ExtremelyLow":
        cmds.append(go.cmd_kwin_latency_policy("ExtremelyLow"))
    return cmds


def _check_kwin(st: go.Status) -> bool:
    return st.kwin_allow_tearing and st.kwin_latency_policy in ("", "ExtremelyLow")


def _check_ananicy(st: go.Status) -> bool:
    # gamemode + ananicy-cpp birlikte aktifken nice değerleri çakışır
    return not (st.has_gamemode and st.ananicy_service == "active")


def _is_pacman(st: go.Status) -> bool:
    return go.has("pacman")


# ---------------------------------------------------------------------------
# Kayıt
# ---------------------------------------------------------------------------

TWEAK_LIST: tuple[Tweak, ...] = (
    Tweak(
        id="max_map_count",
        title="vm.max_map_count = 1048576",
        description=(
            "Modern DX12/Proton oyunları (Hogwarts Legacy, Baldur's Gate 3, Helldivers 2...) "
            "çok sayıda bellek eşlemesi kullanır. Düşük değer harita geçişlerinde çökme ve "
            "stutter yapar. Kalıcı olarak /etc/sysctl.d/99-abrekoptimizer.conf'a yazılır."
        ),
        category="memory",
        severity="critical",
        commands_fn=lambda st: [go.cmd_sysctl({"vm.max_map_count": "1048576"}, persist=True)],
        check_fn=lambda st: None if not st.vm_max_map_count else st.vm_max_map_count >= 1048576,
    ),
    Tweak(
        id="cpu_performance",
        title="CPU governor: performance",
        description=(
            "Frekansı sabit yüksekte tutar; %1 low FPS değerlerini iyileştirir. "
            "Oturumluktur — kalıcılık için game-performance / PPD performance kullanın."
        ),
        category="cpu",
        severity="critical",
        commands_fn=lambda st: [go.cmd_set_governor("performance")],
        check_fn=_check_cpu_governor,
        applicable_fn=lambda st: bool(st.cpu_governor),
    ),
    Tweak(
        id="epp_performance",
        title="AMD EPP: performance",
        description=(
            "amd-pstate-epp sürücüsünde enerji-performans tercihini performance yapar; "
            "CPU saatleri oyun boyunca yukarıda kalır. (Yalnızca AMD amd-pstate sistemler.)"
        ),
        category="cpu",
        severity="critical",
        commands_fn=lambda st: [go.cmd_set_epp("performance")],
        check_fn=_check_epp,
        applicable_fn=lambda st: "amd-pstate" in (st.cpu_driver or "") and bool(st.epp),
    ),
    Tweak(
        id="bbr",
        title="TCP BBR + fq qdisc",
        description=(
            "Online oyunlarda paket jitter'ını azaltır; yüksek gecikmeli bağlantılarda "
            "daha kararlı paket teslimi sağlar. Kalıcı sysctl olarak yazılır."
        ),
        category="network",
        severity="warn",
        commands_fn=lambda st: [go.cmd_enable_bbr(persist=True)],
        check_fn=_check_bbr,
    ),
    Tweak(
        id="zram",
        title="zram (RAM/2, lz4)",
        description=(
            "RAM baskısında disk takası yerine sıkıştırılmış bellek kullanır; 8-16 GB RAM'li "
            "sistemlerde oyunlarda takılmayı azaltır. zram-generator kurar ve etkinleştirir."
        ),
        category="memory",
        severity="info",
        commands_fn=lambda st: [go.cmd_setup_zram()],
        check_fn=lambda st: st.zram_active,
    ),
    Tweak(
        id="swappiness",
        title="Swappiness (zram'a göre akıllı)",
        description=(
            "zram aktifken 180 (CachyOS varsayılanı: hızlı sıkıştırma), zram yokken 10 "
            "(disk swap'ını son çare yapar). Kalıcı sysctl olarak yazılır."
        ),
        category="memory",
        severity="info",
        commands_fn=_cmd_swappiness,
        check_fn=_check_swappiness,
    ),
    Tweak(
        id="thp_madvise",
        title="Transparent Hugepage: madvise",
        description=(
            "'always' modu her bellek ayırmada hugepage arayarak gecikme sıçramaları yaratır; "
            "'madvise' aynı faydayı kontrollü verir."
        ),
        category="memory",
        severity="warn",
        commands_fn=lambda st: [go.cmd_set_thp("madvise")],
        check_fn=_check_thp,
        applicable_fn=lambda st: bool(st.thp),
    ),
    Tweak(
        id="scx_bpfland",
        title="scx_bpfland Gaming scheduler",
        description=(
            "sched-ext tabanlı oyun öncelikli scheduler. Hibrit CPU'larda en stabil seçenek; "
            "scx_lavd'da bilinen bellek sızıntısı (#3340) nedeniyle tercih edilmez."
        ),
        category="cpu",
        severity="warn",
        commands_fn=lambda st: [go.cmd_scx_set_scheduler("scx_bpfland", "gaming")],
        check_fn=lambda st: go.scx_basename(st.scx_running) == "bpfland",
        applicable_fn=lambda st: st.has_scx_loader,
    ),
    Tweak(
        id="gamemode",
        title="GameMode kur",
        description=(
            "Oyun çalışırken CPU governor'ı performance yapar, sürece öncelik verir ve "
            "I/O önceliğini artırır. Başlatma seçeneklerinde 'gamemoderun' ile çağrılır."
        ),
        category="tools",
        severity="info",
        commands_fn=lambda st: _install_cmd(_arch_pkg("gamemode", lib32=True)),
        check_fn=lambda st: st.has_gamemode,
    ),
    Tweak(
        id="mangohud",
        title="MangoHud kur",
        description=(
            "FPS, frametime ve donanım gösterge paneli. Başlatma seçeneklerine 'mangohud' "
            "eklenerek veya gamescope içinde '--mangoapp' ile kullanılır."
        ),
        category="tools",
        severity="info",
        commands_fn=lambda st: _install_cmd(_arch_pkg("mangohud", lib32=True)),
        check_fn=lambda st: st.has_mangohud,
    ),
    Tweak(
        id="gamescope",
        title="Gamescope kur",
        description=(
            "Düşük gecikmeli mikro-compositor: çözünürlük ölçekleme, FSR, 4:3 stretch ve "
            "tam ekran için kullanılır."
        ),
        category="tools",
        severity="info",
        commands_fn=lambda st: _install_cmd(["gamescope"]),
        check_fn=lambda st: st.has_gamescope,
    ),
    Tweak(
        id="shader_cache_size",
        title="Shader önbelleği limiti (12 GB)",
        description=(
            "~/.config/environment.d/abrek-gaming.conf dosyasına Mesa için "
            "MESA_SHADER_CACHE_MAX_SIZE=12G, NVIDIA için __GL_SHADER_DISK_CACHE_SIZE=12000000000 "
            "yazar. Derlenmiş shadert'lar daha uzun süre saklanır, stutter azalır. "
            "Değişiklik yeniden oturum açınca etkinleşir."
        ),
        category="gpu",
        severity="info",
        commands_fn=lambda st: _cmd_shader_env(st),
        check_fn=_check_shader_env,
        applicable_fn=lambda st: bool(st.gpu_vendor),
    ),
    Tweak(
        id="nvidia_max_perf",
        title="NVIDIA: Prefer Maximum Performance",
        description=(
            "PowerMizer'ı maksimum performansa sabitler. Oturumluktur (yeniden başlatınca "
            "sıfırlanır); kalıcılık için NVIDIA ayarlarından veya autostart'tan çağırın."
        ),
        category="gpu",
        severity="info",
        commands_fn=lambda st: [go.cmd_nvidia_max_perf()],
        check_fn=lambda st: None,
        applicable_fn=lambda st: st.gpu_vendor == "NVIDIA",
    ),
    Tweak(
        id="amd_gpu_perf",
        title="AMD GPU: performance level = high",
        description=(
            "GPU saatlerini oyun süresince yukarıda tutar; düşük güç durumundan kaynaklanan "
            "mikro-stutter'ları azaltır. Kartı zorlar, sıcaklığı izleyin."
        ),
        category="gpu",
        severity="warn",
        commands_fn=lambda st: [go.cmd_amd_gpu_perf_level("high")],
        check_fn=_check_amd_gpu,
        applicable_fn=lambda st: st.gpu_vendor == "AMD",
    ),
    Tweak(
        id="kwin_tearing",
        title="KWin AllowTearing + düşük gecikme politikası",
        description=(
            "Wayland'de compositor kapatılamaz; bunun yerine KWin'de tearing izni verilir "
            "ve LatencyPolicy=ExtremelyLow yapılır. VRR monitörlerde oyunlarda gecikmeyi "
            "belirgin azaltır. (KDE Plasma + Wayland)"
        ),
        category="compositor",
        severity="info",
        commands_fn=_cmd_kwin,
        check_fn=_check_kwin,
        applicable_fn=lambda st: st.is_kde and st.is_wayland,
    ),
    Tweak(
        id="pipewire_rt",
        title="PipeWire RT önceliği",
        description=(
            "Ses sunucusuna gerçek zamanlı öncelik verir; oyunda ses çıtırtısı ve "
            "gecikmelerini azaltır. Yeniden oturum açmanız önerilir."
        ),
        category="audio",
        severity="info",
        commands_fn=lambda st: [go.cmd_pipewire_rt()],
        check_fn=lambda st: st.pipewire_rt,
    ),
    Tweak(
        id="ananicy_conflict",
        title="ananicy-cpp çakışmasını gider",
        description=(
            "GameMode ile ananicy-cpp birlikte aktifken süreç öncelikleri çakışabilir; "
            "oyunlarda öngörülemez nice değerleri oluşur. ananicy-cpp servisini kapatın."
        ),
        category="cpu",
        severity="warn",
        commands_fn=lambda st: [go.cmd_disable_service("ananicy-cpp.service")],
        check_fn=_check_ananicy,
        applicable_fn=lambda st: st.has_ananicy_cpp,
    ),
    Tweak(
        id="proton_cachyos",
        title="Proton-CachyOS kur",
        description=(
            "CachyOS'un optimizasyonlu Proton sürümü (fsync, NTSync, oyun yamaları). "
            "Steam'de .desktop menüsünden seçilebilir hale gelir; Proton oyunlarında tercih edin."
        ),
        category="tools",
        severity="info",
        commands_fn=lambda st: _install_cmd(["proton-cachyos"]),
        check_fn=lambda st: st.has_proton_cachyos,
        applicable_fn=_is_pacman,
    ),
    Tweak(
        id="game_performance",
        title="game-performance wrapper (CachyOS)",
        description=(
            "CachyOS'un game-performance betiği: oyun açılırken PPD performance, governor ve "
            "scheduler ayarlarını otomatik uygular. Başlatma seçeneklerinde "
            "'game-performance %command%' şeklinde kullanılır."
        ),
        category="tools",
        severity="info",
        commands_fn=lambda st: _install_cmd(["cachyos-settings"]),
        check_fn=lambda st: st.has_game_performance,
        applicable_fn=_is_pacman,
    ),
)

TWEAKS: dict[str, Tweak] = {t.id: t for t in TWEAK_LIST}


def get_tweak(tweak_id: str) -> Tweak | None:
    return TWEAKS.get(tweak_id)


def tweaks_for_game(game: GameProfile, st: go.Status | None = None) -> list[Tweak]:
    """Oyunun tweak listesini profildeki sırayla döndürür (uygulanamayanlar hariç)."""
    out: list[Tweak] = []
    for tid in game.tweak_ids:
        tw = TWEAKS.get(tid)
        if tw is None:
            continue
        if st is not None and not tw.applicable(st):
            continue
        out.append(tw)
    return out


def apply_plan(
    tweaks: list[Tweak], st: go.Status,
) -> tuple[list[list[str]], list[str], list[Tweak]]:
    """Uygulanması gereken (``state == needed``) tweak'lerin komutlarını toplar.

    Dönüş: ``(komutlar, açıklamalar, ilgili_tweakler)``.
    """
    cmds: list[list[str]] = []
    descs: list[str] = []
    applied: list[Tweak] = []
    for tw in tweaks:
        if tw.state(st) != STATE_NEEDED:
            continue
        tw_cmds = tw.commands(st)
        if not tw_cmds:
            continue
        applied.append(tw)
        for c in tw_cmds:
            cmds.append(c)
            descs.append(tw.title)
    return cmds, descs, applied


def summarize(tweaks: list[Tweak], st: go.Status) -> tuple[int, int, int]:
    """``(uygun, uygulanmalı, manuel)`` sayıları — uygulanamayanlar sayılmaz."""
    ok = needed = manual = 0
    for tw in tweaks:
        s = tw.state(st)
        if s == STATE_OK:
            ok += 1
        elif s == STATE_NEEDED:
            needed += 1
        elif s == STATE_MANUAL:
            manual += 1
    return ok, needed, manual
