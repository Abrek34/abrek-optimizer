"""Sistem sağlık denetimi (Doctor) — CLI ve Doctor sekmesi için ortak çekirdek."""
from __future__ import annotations

import contextlib
import json
import re
import shutil
import time
from dataclasses import asdict, dataclass, field
from pathlib import Path
from typing import Any

from abrekoptimizer import __version__
from abrekoptimizer.core import gameopt as go
from abrekoptimizer.core.privops import find_helper, pkexec_path

LEGACY_SUDOERS = "/etc/sudoers.d/90-abrek-optimizer"
ABREK_SYSCTL_CONF = "/etc/sysctl.d/99-abrekoptimizer.conf"
ABREK_SYSCTL_BAK = "/etc/sysctl.d/99-abrekoptimizer.bak"
_SYSCTL_LINE_RE = re.compile(r"^\s*#|^\s*$|^\s*[A-Za-z0-9_-]+(?:\.[A-Za-z0-9_-]+)*\s*=\s*\S+")


@dataclass
class DoctorCheck:
    id: str
    title: str
    status: str  # ok | info | warn | error
    detail: str
    hint: str = ""


@dataclass
class DoctorReport:
    created_at: float = field(default_factory=time.time)
    version: str = __version__
    kernel: str = ""
    checks: list[DoctorCheck] = field(default_factory=list)

    def count(self, status: str) -> int:
        return sum(1 for c in self.checks if c.status == status)

    @property
    def ok_count(self) -> int:
        return self.count("ok")

    @property
    def warn_count(self) -> int:
        return self.count("warn")

    @property
    def error_count(self) -> int:
        return self.count("error")

    @property
    def info_count(self) -> int:
        return self.count("info")

    @property
    def healthy(self) -> bool:
        return self.error_count == 0

    def to_dict(self) -> dict[str, Any]:
        return {
            "created_at": self.created_at,
            "version": self.version,
            "kernel": self.kernel,
            "healthy": self.healthy,
            "summary": {
                "ok": self.ok_count,
                "info": self.info_count,
                "warn": self.warn_count,
                "error": self.error_count,
            },
            "checks": [asdict(c) for c in self.checks],
        }

    def to_json(self) -> str:
        return json.dumps(self.to_dict(), ensure_ascii=False, indent=2)

    def format_text(self) -> str:
        icons = {"ok": "[OK]", "info": "[BİLGİ]", "warn": "[UYARI]", "error": "[HATA]"}
        lines = [
            f"Abrek Optimizer Doctor v{self.version}  (Kernel: {self.kernel})",
            f"Özet: {self.ok_count} tamam, {self.info_count} bilgi, "
            f"{self.warn_count} uyarı, {self.error_count} hata",
            "",
        ]
        for c in self.checks:
            lines.append(f"{icons.get(c.status, '[?]'):8} {c.title}: {c.detail}")
            if c.hint:
                lines.append(f"         → {c.hint}")
        return "\n".join(lines)


def _check_privileged_helper(report: DoctorReport) -> None:
    helper = find_helper()
    pkexec = pkexec_path()
    if helper is not None and pkexec is not None:
        report.checks.append(DoctorCheck(
            "privhelper", "Ayrıcalıklı yardımcı", "ok",
            f"Kurulu ve güvenilir: {helper}",
        ))
    elif helper is not None and pkexec is None:
        report.checks.append(DoctorCheck(
            "privhelper", "Ayrıcalıklı yardımcı", "error",
            "privhelper kurulu ancak pkexec (polkit) bulunamadı.",
            "polkit paketini kurun (ör. pacman -S polkit).",
        ))
    else:
        report.checks.append(DoctorCheck(
            "privhelper", "Ayrıcalıklı yardımcı", "warn",
            "privhelper kurulu değil; uygulama ayrıcalıklı işlemler için terminale düşer.",
            "Güvenli pkexec tabanlı kullanım için: ./install.sh --system-only",
        ))
    if Path(LEGACY_SUDOERS).exists():
        report.checks.append(DoctorCheck(
            "legacy_sudoers", "Eski NOPASSWD sudoers kuralı", "warn",
            f"{LEGACY_SUDOERS} hâlâ mevcut — şifresiz geniş sudo yetkisi verir.",
            "Kaldırın: sudo rm -f /etc/sudoers.d/90-abrek-optimizer (yeni sürüm gerekmez).",
        ))
    else:
        report.checks.append(DoctorCheck(
            "legacy_sudoers", "Eski NOPASSWD sudoers kuralı", "ok",
            "Bulunmuyor (güvenli).",
        ))
    wrapper = shutil.which("abrek-optimizer")
    if wrapper:
        report.checks.append(DoctorCheck(
            "cli_wrapper", "abrek-optimizer komutu", "ok", f"PATH'te: {wrapper}",
        ))
    else:
        report.checks.append(DoctorCheck(
            "cli_wrapper", "abrek-optimizer komutu", "info",
            "PATH'te yok. Oyun sarmalayıcısı (--game) için install.sh gerekli.",
            "Kurmak için: ./install.sh",
        ))


def _check_sysctl_conf(report: DoctorReport) -> None:
    conf = Path(ABREK_SYSCTL_CONF)
    if not conf.exists():
        report.checks.append(DoctorCheck(
            "sysctl_conf", "Abrek sysctl dosyası", "info",
            f"{ABREK_SYSCTL_CONF} yok (kalıcı sysctl ayarı yazılmamış).",
        ))
        return
    try:
        text = conf.read_text(encoding="utf-8", errors="replace")
    except OSError as e:
        report.checks.append(DoctorCheck(
            "sysctl_conf", "Abrek sysctl dosyası", "warn", f"Okunamadı: {e}",
        ))
        return
    bad = [ln.strip() for ln in text.splitlines() if ln.strip() and not _SYSCTL_LINE_RE.match(ln)]
    if bad:
        report.checks.append(DoctorCheck(
            "sysctl_conf", "Abrek sysctl dosyası", "warn",
            f"{len(bad)} geçersiz satır: {bad[0][:60]!r}",
            "Dosyayı düzeltin veya Abrek Optimizer sysctl ayarlarını geri alın.",
        ))
    else:
        extra = " (yedek mevcut)" if Path(ABREK_SYSCTL_BAK).exists() else ""
        report.checks.append(DoctorCheck(
            "sysctl_conf", "Abrek sysctl dosyası", "ok", f"Geçerli{extra}.",
        ))


def _check_cpu_power(st: go.Status, report: DoctorReport) -> None:
    if st.cpu_governor:
        if st.cpu_governor == "performance":
            report.checks.append(DoctorCheck(
                "governor", "CPU governor", "ok", "performance (oyun için ideal).",
            ))
        else:
            report.checks.append(DoctorCheck(
                "governor", "CPU governor", "warn",
                f"Şu an '{st.cpu_governor}'; performance değil.",
                "Oyun Modu → CPU governor → performance ya da hazır profil uygulayın.",
            ))
    else:
        report.checks.append(DoctorCheck(
            "governor", "CPU governor", "info", "cpufreq bilgisi okunamadı (sanal makine olabilir).",
        ))
    if st.epp:
        if st.epp == "performance":
            report.checks.append(DoctorCheck(
                "epp", "AMD EPP", "ok", "performance.",
            ))
        else:
            report.checks.append(DoctorCheck(
                "epp", "AMD EPP", "warn",
                f"Şu an '{st.epp}'; performance değil.",
                "Oyun Modu → AMD EPP → performance.",
            ))
    if st.power_profile:
        if st.power_profile == "performance":
            report.checks.append(DoctorCheck(
                "ppd", "Güç profili (PPD)", "ok", "performance.",
            ))
        else:
            report.checks.append(DoctorCheck(
                "ppd", "Güç profili (PPD)", "warn",
                f"Şu an '{st.power_profile}'; performance değil.",
                "Oyun Modu → Güç profili → performance.",
            ))


def _check_memory_network(st: go.Status, report: DoctorReport) -> None:
    cc_ok = st.tcp_cc in ("bbr", "bbr3") and st.tcp_qdisc == "fq"
    report.checks.append(DoctorCheck(
        "bbr", "TCP BBR + fq", "ok" if cc_ok else "info",
        f"{st.tcp_cc or '?'} / {st.tcp_qdisc or '?'}"
        + ("" if cc_ok else " — BBR+fq önerilir (düşük gecikme, yüksek throughput)."),
        "" if cc_ok else "Öneriler → TCP BBR + fq qdisc.",
    ))
    if st.zram_active:
        sw_ok = st.swappiness >= 100
        detail = f"swappiness={st.swappiness} (zram aktif)"
        if not sw_ok:
            detail += "; zram varken 100+ önerilir."
        report.checks.append(DoctorCheck(
            "swappiness", "Swappiness", "ok" if sw_ok else "warn", detail,
            "" if sw_ok else "Oyun Modu → Swappiness (zram için 180).",
        ))
    else:
        sw_ok = st.swappiness <= 30
        report.checks.append(DoctorCheck(
            "swappiness", "Swappiness", "ok" if sw_ok else "info",
            f"swappiness={st.swappiness} (zram yok)",
            "" if sw_ok else "SSD/oyun için 10 önerilir.",
        ))
    thp_ok = st.thp in ("madvise", "never")
    report.checks.append(DoctorCheck(
        "thp", "Transparent Hugepage", "ok" if thp_ok else "warn",
        f"{st.thp or 'bilinmiyor'}" + ("" if thp_ok else " — 'always' gecikme dalgalanması yapabilir."),
        "" if thp_ok else "Oyun Modu → THP → madvise.",
    ))
    mm_ok = st.vm_max_map_count >= 1000000
    report.checks.append(DoctorCheck(
        "max_map_count", "vm.max_map_count", "ok" if mm_ok else "info",
        f"{st.vm_max_map_count}",
        "" if mm_ok else "Proton oyunları için 1048576 önerilir.",
    ))
    if st.zram_active:
        report.checks.append(DoctorCheck(
            "zram", "zram", "ok", f"Aktif ({st.zram_size // (1024 * 1024)} MiB).",
        ))
    else:
        report.checks.append(DoctorCheck(
            "zram", "zram", "info", "Aktif değil (isteğe bağlı; düşük RAM'de yararlı).",
        ))


def _check_scheduler(st: go.Status, report: DoctorReport) -> None:
    base = go.scx_basename(st.scx_running)
    if base == "bpfland":
        report.checks.append(DoctorCheck(
            "scx", "SCX scheduler", "ok", f"scx_bpfland çalışıyor ({st.scx_running}).",
        ))
    elif base:
        report.checks.append(DoctorCheck(
            "scx", "SCX scheduler", "warn",
            f"scx_{base} çalışıyor; oyunlar için scx_bpfland önerilir.",
            "Oyun Modu → SCX scheduler → scx_bpfland (Gaming).",
        ))
    elif st.has_scx_loader or st.scx_loader_service == "active":
        report.checks.append(DoctorCheck(
            "scx", "SCX scheduler", "warn",
            f"scx_loader kurulu/aktif (servis: {st.scx_loader_service or '?'}) ama scheduler yüklü değil.",
            "scx_loader servisini yeniden başlatın veya Oyun Modu'ndan scx_bpfland seçin.",
        ))
    else:
        report.checks.append(DoctorCheck(
            "scx", "SCX scheduler", "info",
            "scx_loader kurulu değil (isteğe bağlı; sched-ext çekirdek desteği gerekir).",
        ))
    if st.ananicy_service == "active" and st.has_gamemode:
        report.checks.append(DoctorCheck(
            "ananicy", "ananicy-cpp / GameMode çakışması", "warn",
            "ananicy-cpp aktif ve GameMode kurulu; süreç öncelikleri çakışabilir.",
            "Oyun Profilleri → 'ananicy-cpp çakışmasını gider' tweak'ini uygulayın.",
        ))
    elif st.ananicy_service == "active":
        report.checks.append(DoctorCheck(
            "ananicy", "ananicy-cpp", "info", "Aktif (GameMode yok, çakışma beklenmiyor).",
        ))


def _check_gpu(st: go.Status, report: DoctorReport) -> None:
    if st.gpu_vendor == "AMD":
        if st.amd_gpu_level == "high":
            report.checks.append(DoctorCheck(
                "amd_gpu_level", "AMD GPU performans seviyesi", "ok",
                "high (power_dpm_force_performance_level).",
            ))
        elif st.amd_gpu_level:
            report.checks.append(DoctorCheck(
                "amd_gpu_level", "AMD GPU performans seviyesi", "warn",
                f"Şu an '{st.amd_gpu_level}'; oyun sırasında clock düşüşü/stutter olabilir.",
                "Oyun Modu → AMD GPU → high (oturumluk) veya oyun profili/sarmalayıcı.",
            ))
        else:
            report.checks.append(DoctorCheck(
                "amd_gpu_level", "AMD GPU performans seviyesi", "warn",
                "Seviye okunamadı (sürücü meşgul olabilir veya sysfs erişilemez).",
                "Oyun Modu → AMD GPU → high uygulayın; sürücünün izin verdiğini doğrulayın.",
            ))
        if st.amd_x3d_mode:
            report.checks.append(DoctorCheck(
                "amd_x3d", "AMD 3D V-Cache", "ok",
                f"Mod: {st.amd_x3d_mode} ({st.amd_x3d_path}).",
            ))
    elif st.gpu_vendor == "NVIDIA":
        report.checks.append(DoctorCheck(
            "gpu", "GPU", "info",
            f"NVIDIA: {st.gpu_name}. Oyunlarda PowerMizer maksimum performans önerilir.",
        ))
    elif st.gpu_vendor:
        report.checks.append(DoctorCheck("gpu", "GPU", "info", f"{st.gpu_vendor} {st.gpu_name}"))
    else:
        report.checks.append(DoctorCheck("gpu", "GPU", "info", "GPU tespit edilemedi."))


def _check_desktop_audio(st: go.Status, report: DoctorReport) -> None:
    if st.is_kde:
        parts = []
        if st.kwin_allow_tearing:
            parts.append("AllowTearing=true")
        if st.kwin_latency_policy:
            parts.append(f"LatencyPolicy={st.kwin_latency_policy}")
        kwin_ok = st.kwin_allow_tearing and st.kwin_latency_policy == "ExtremelyLow"
        report.checks.append(DoctorCheck(
            "kwin", "KWin gecikme ayarları", "ok" if kwin_ok else "info",
            ", ".join(parts) if parts else "AllowTearing/LatencyPolicy ayarlanmamış.",
            "" if kwin_ok else "KWin şeffaflık/gecikme kartından AllowTearing + ExtremelyLow uygulayın.",
        ))
    report.checks.append(DoctorCheck(
        "pipewire", "PipeWire RT önceliği", "ok" if st.pipewire_rt else "info",
        "Aktif (SCHED_FIFO/RR)." if st.pipewire_rt else "RT önceliği yok (ses çıtırtısı olasılığı).",
        "" if st.pipewire_rt else "Oyun Modu → PipeWire RT önceliği.",
    ))


def _check_tools(st: go.Status, report: DoctorReport) -> None:
    missing = [
        name for name, present in (
            ("MangoHud", st.has_mangohud),
            ("GameMode", st.has_gamemode),
            ("Gamescope", st.has_gamescope),
        ) if not present
    ]
    if missing:
        report.checks.append(DoctorCheck(
            "gaming_tools", "Oyun araçları", "info",
            "Kurulu olmayan isteğe bağlı araçlar: " + ", ".join(missing),
            "Oyun Profilleri → Eksik tweak'leri uygula veya Oyun Modu → Oyun araçları.",
        ))
    else:
        report.checks.append(DoctorCheck(
            "gaming_tools", "Oyun araçları", "ok",
            "MangoHud, GameMode ve Gamescope kurulu.",
        ))
    if st.mitigations_off:
        report.checks.append(DoctorCheck(
            "mitigations", "CPU mitigations", "info",
            "mitigations=off çekirdek parametresi aktif (daha yüksek performans, daha düşük güvenlik).",
        ))
    if st.split_lock_detect:
        status = "ok" if st.split_lock_detect in ("warn", "off") else "info"
        report.checks.append(DoctorCheck(
            "split_lock", "split_lock_detect", status, f"{st.split_lock_detect}",
        ))


def run_doctor(st: go.Status | None = None, *, include_sysctl_file: bool = True) -> DoctorReport:
    """Tüm denetimleri çalıştırır. ``st`` verilmezse sistem durumu okunur."""
    if st is None:
        st = go.read_status()
    report = DoctorReport(kernel=st.kernel)
    _check_privileged_helper(report)
    if include_sysctl_file:
        _check_sysctl_conf(report)
    _check_cpu_power(st, report)
    _check_memory_network(st, report)
    _check_scheduler(st, report)
    _check_gpu(st, report)
    _check_desktop_audio(st, report)
    _check_tools(st, report)
    return report


def doctor_exit_code(report: DoctorReport) -> int:
    """CLI çıkış kodu: hata varsa 1, yoksa 0."""
    return 1 if report.error_count > 0 else 0


def check_summary_counts(report: DoctorReport) -> dict[str, int]:
    with contextlib.suppress(Exception):
        return report.to_dict()["summary"]
    return {}
