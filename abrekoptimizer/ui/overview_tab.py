"""Sistem özeti sekmesi."""
from __future__ import annotations

from PySide6.QtCore import Qt, QTimer
from PySide6.QtWidgets import (
    QFormLayout,
    QFrame,
    QGroupBox,
    QHBoxLayout,
    QLabel,
    QProgressBar,
    QVBoxLayout,
    QWidget,
)

from abrekoptimizer.core import cleaner as cl
from abrekoptimizer.core import gameopt as go
from abrekoptimizer.core import perfmon as pm
from abrekoptimizer.core import trend
from abrekoptimizer.i18n import tr as _
from abrekoptimizer.ui import theme
from abrekoptimizer.ui.game_tab import GameStatusWorker


class OverviewTab(QWidget):
    def __init__(self):
        super().__init__()
        layout = QVBoxLayout(self)
        layout.setContentsMargins(10, 10, 10, 10)
        layout.setSpacing(10)

        # --- Canlı ölçerler (renk kodlu kartlar)
        grid = QHBoxLayout()
        grid.setSpacing(8)
        self.cpu_bar = self._meter(_("CPU"), "cpu", theme.ACCENT)
        self.mem_bar = self._meter(_("RAM"), "ram", theme.VIOLET)
        self.gpu_bar = self._meter(_("GPU"), "gpu", theme.SUCCESS)
        self.disk_bar = self._meter(_("Disk /"), "disk", theme.WARN)
        for w in (self.cpu_bar, self.mem_bar, self.gpu_bar, self.disk_bar):
            grid.addWidget(w, 1)
        layout.addLayout(grid)

        # --- Bilgi + sağlık skoru kartları
        top = QHBoxLayout()
        top.setSpacing(8)

        info_card = QFrame()
        theme.make_card(info_card)
        iv = QVBoxLayout(info_card)
        iv.setContentsMargins(14, 10, 14, 12)
        iv.setSpacing(4)
        info_title = QLabel(_("Canlı Durum"))
        info_title.setStyleSheet(f"color: {theme.ACCENT}; font-weight: 700; background: transparent;")
        iv.addWidget(info_title)
        self.info_lbl = QLabel("—")
        self.info_lbl.setTextFormat(Qt.RichText)
        self.info_lbl.setWordWrap(True)
        self.info_lbl.setStyleSheet(f"color: {theme.TEXT_SOFT}; background: transparent;")
        iv.addWidget(self.info_lbl)
        iv.addStretch(1)
        top.addWidget(info_card, 3)

        score_card = QFrame()
        theme.make_card(score_card)
        score_card.setMinimumWidth(190)
        sv = QVBoxLayout(score_card)
        sv.setContentsMargins(14, 10, 14, 12)
        sv.setSpacing(4)
        score_title = QLabel(_("Sağlık skoru"))
        score_title.setStyleSheet(f"color: {theme.ACCENT}; font-weight: 700; background: transparent;")
        sv.addWidget(score_title)
        self.score_lbl = QLabel(_("Hesaplanıyor..."))
        self.score_lbl.setTextFormat(Qt.RichText)
        self.score_lbl.setWordWrap(True)
        self.score_lbl.setStyleSheet("background: transparent;")
        sv.addWidget(self.score_lbl)
        self.score_bar = QProgressBar()
        self.score_bar.setRange(0, 100)
        self.score_bar.setTextVisible(False)
        self.score_bar.setFixedHeight(10)
        self.score_bar.setProperty("tone", "warn")
        sv.addWidget(self.score_bar)
        sv.addStretch(1)
        top.addWidget(score_card, 1)
        layout.addLayout(top)

        self.status_box = QGroupBox(_("Sistem Durumu"))
        self.status_form = QFormLayout(self.status_box)
        self.status_form.setVerticalSpacing(5)
        layout.addWidget(self.status_box)
        layout.addStretch(1)

        self.timer = QTimer(self)
        self.timer.timeout.connect(self._tick_bars)
        self.timer.start(1500)
        self._status_timer = QTimer(self)
        self._status_timer.timeout.connect(self.reload)
        self._status_timer.start(10_000)
        self._worker = None
        self.reload()
        self._tick_bars()

    def _meter(self, label: str, tone: str, color: str) -> QFrame:
        card = QFrame()
        theme.make_card(card)
        card.setMinimumHeight(70)
        v = QVBoxLayout(card)
        v.setContentsMargins(12, 8, 12, 10)
        v.setSpacing(6)
        lbl = QLabel(label.upper())
        lbl.setStyleSheet(
            f"color: {color}; font-weight: 800; font-size: 11px; letter-spacing: 0.5px; background: transparent;"
        )
        v.addWidget(lbl)
        bar = QProgressBar()
        bar.setRange(0, 100)
        bar.setFormat("%p%")
        bar.setFixedHeight(18)
        bar.setProperty("tone", tone)
        v.addWidget(bar)
        card.bar = bar
        return card

    def _tick_bars(self):
        try:
            s = pm.snapshot()
        except Exception:
            return
        self.cpu_bar.bar.setValue(int(s.cpu_percent))
        self.mem_bar.bar.setValue(int(s.mem_percent))
        self.gpu_bar.bar.setValue(int(s.gpu_busy))
        self.disk_bar.bar.setValue(int(s.disk_percent))
        up = pm.format_uptime(pm.uptime_seconds())
        self.info_lbl.setText(
            _("Açık kalma: <b>{up}</b> &nbsp;|&nbsp; CPU: {cpu:.0f}°C &nbsp;|&nbsp; "
              "RAM: <b>{used}</b> / {total} &nbsp;|&nbsp; Disk: <b>{dused}</b> / {dtotal} &nbsp;|&nbsp; "
              "Süreç: <b>{procs}</b> &nbsp;|&nbsp; Yük: {l1:.2f}").format(
                up=up, cpu=s.cpu_temp_c, used=cl.human_size(s.mem_used),
                total=cl.human_size(s.mem_total), dused=cl.human_size(s.disk_used),
                dtotal=cl.human_size(s.disk_total), procs=s.process_count, l1=s.load_avg[0])
        )

    def reload(self):
        if self._worker and self._worker.isRunning():
            return
        self._worker = GameStatusWorker()
        self._worker.done.connect(self._render)
        self._worker.start()

    def _render(self, st):
        if self.sender() is not self._worker:
            return
        while self.status_form.rowCount():
            self.status_form.removeRow(0)

        def row(k, v):
            lbl_v = QLabel(str(v) if v != "" else "—")
            lbl_v.setTextInteractionFlags(Qt.TextSelectableByMouse)
            lbl_v.setWordWrap(True)
            self.status_form.addRow(QLabel(f"<b>{k}</b>"), lbl_v)

        row(_("Kernel"), f"{st.kernel}  " + ("✓ CachyOS" if st.is_cachyos_kernel else ""))
        row(_("CPU"), f"{st.cpu_model} ({st.cpu_vendor})")
        row(_("Governor"), st.cpu_governor)
        row(_("Güç profili (PPD)"), st.power_profile)
        row(_("Çalışan SCX"), st.scx_running or _("(kapalı)"))
        row(_("TCP congestion"), f"{st.tcp_cc} | {st.tcp_qdisc}")
        row(_("Swappiness"), st.swappiness)
        row(_("Transparent Hugepage"), st.thp)
        row("zram / zswap", f"zram={_('aktif') if st.zram_active else _('kapalı')} | zswap={_('aktif') if st.zswap_enabled else _('kapalı')}")
        row(_("GPU"), f"{st.gpu_vendor} {st.gpu_name}")
        row(_("Mitigations off"), _("EVET") if st.mitigations_off else _("hayır"))

        try:
            recs = go.recommended_for_competitive_fps(st)
        except Exception:
            recs = []
        crit = sum(1 for r in recs if r.severity == "critical")
        warn = sum(1 for r in recs if r.severity == "warn")
        score = max(0, 100 - 15 * crit - 5 * warn)
        try:
            s = pm.snapshot()
            trend.record_sample(score, s.disk_used, s.mem_used)
        except Exception:
            pass
        color = theme.score_color(score)
        self.score_lbl.setText(
            f"<div style='font-size: 30px; font-weight: 800; color: {color};'>{score}"
            f"<span style='font-size: 13px; font-weight: 500; color: {theme.TEXT_MUTED};'> / 100</span></div>"
            f"<div style='font-size: 12px; color: {theme.TEXT_MUTED};'>"
            + _("{crit} kritik, {warn} uyarı önerisi").format(crit=crit, warn=warn)
            + "</div>"
        )
        tone = "good" if score >= 85 else "warn" if score >= 60 else "bad"
        theme.set_prop(self.score_bar, "tone", tone)
        self.score_bar.setValue(score)
