"""Sistem özeti sekmesi."""
from __future__ import annotations

import html

from PySide6.QtCore import Qt, QTimer, Signal
from PySide6.QtWidgets import (
    QFormLayout,
    QFrame,
    QGroupBox,
    QHBoxLayout,
    QLabel,
    QProgressBar,
    QPushButton,
    QScrollArea,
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

# Sağlık kartında doğrudan gösterilecek en fazla kritik/uyarı önerisi sayısı.
_DETAIL_LIMIT = 4


class _ScoreCard(QFrame):
    """Tıklanabilir sağlık skoru kartı."""

    clicked = Signal()

    def mouseReleaseEvent(self, event):
        if event.button() == Qt.MouseButton.LeftButton and self.rect().contains(event.position().toPoint()):
            self.clicked.emit()
        super().mouseReleaseEvent(event)


class OverviewTab(QWidget):
    # Özet'teki sağlık kartından Oyun Modu → Öneriler sayfasına geçiş isteği.
    recommendations_requested = Signal()

    def __init__(self):
        super().__init__()
        outer = QVBoxLayout(self)
        outer.setContentsMargins(0, 0, 0, 0)
        outer.setSpacing(0)
        scroll = QScrollArea()
        scroll.setWidgetResizable(True)
        scroll.setFrameShape(QFrame.Shape.NoFrame)
        content = QWidget()
        layout = QVBoxLayout(content)
        layout.setContentsMargins(10, 6, 10, 6)
        layout.setSpacing(8)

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

        score_card = _ScoreCard()
        self.score_card = score_card
        theme.make_card(score_card)
        score_card.setMinimumWidth(280)
        score_card.setCursor(Qt.CursorShape.PointingHandCursor)
        score_card.setToolTip(_("Puan = 100 − 15×kritik − 5×uyarı. Ayrıntılar için tıklayın."))
        score_card.clicked.connect(self.recommendations_requested)
        sv = QVBoxLayout(score_card)
        sv.setContentsMargins(14, 10, 14, 12)
        sv.setSpacing(4)

        head = QHBoxLayout()
        head.setContentsMargins(0, 0, 0, 0)
        head.setSpacing(6)
        score_title = QLabel(_("Sağlık skoru"))
        score_title.setStyleSheet(f"color: {theme.ACCENT}; font-weight: 700; background: transparent;")
        head.addWidget(score_title)
        head.addStretch(1)
        self.score_link = QPushButton(_("Önerileri gör →"))
        self.score_link.setCursor(Qt.CursorShape.PointingHandCursor)
        self.score_link.setToolTip(_("Oyun Modu → Öneriler sekmesini açar"))
        self.score_link.setStyleSheet(
            f"QPushButton {{ background: transparent; border: none; padding: 0; color: {theme.ACCENT};"
            f" font-weight: 600; }} QPushButton:hover {{ color: {theme.ACCENT_HOVER}; }}"
        )
        self.score_link.clicked.connect(lambda: self.recommendations_requested.emit())
        head.addWidget(self.score_link)
        sv.addLayout(head)

        self.score_lbl = QLabel(_("Hesaplanıyor..."))
        self.score_lbl.setTextFormat(Qt.RichText)
        self.score_lbl.setWordWrap(True)
        self.score_lbl.setStyleSheet("background: transparent;")
        sv.addWidget(self.score_lbl)
        self.score_bar = QProgressBar()
        self.score_bar.setRange(0, 100)
        self.score_bar.setTextVisible(False)
        self.score_bar.setFixedHeight(8)
        self.score_bar.setProperty("tone", "warn")
        sv.addWidget(self.score_bar)
        self.score_details = QLabel("")
        self.score_details.setTextFormat(Qt.RichText)
        self.score_details.setWordWrap(True)
        self.score_details.setStyleSheet(
            f"background: transparent; color: {theme.TEXT_SOFT}; font-size: 11px;"
        )
        self.score_details.setVisible(False)
        sv.addWidget(self.score_details)
        sv.addStretch(1)
        top.addWidget(score_card, 2)
        layout.addLayout(top)

        self.status_box = QGroupBox(_("Sistem Durumu"))
        self.status_form = QFormLayout(self.status_box)
        self.status_form.setVerticalSpacing(2)
        layout.addWidget(self.status_box)
        layout.addStretch(1)
        scroll.setWidget(content)
        outer.addWidget(scroll)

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
        crit_recs = [r for r in recs if r.severity == "critical"]
        warn_recs = [r for r in recs if r.severity == "warn"]
        info_recs = [r for r in recs if r.severity == "info"]
        crit, warn = len(crit_recs), len(warn_recs)
        score = max(0, 100 - 15 * crit - 5 * warn)
        try:
            s = pm.snapshot()
            trend.record_sample(score, s.disk_used, s.mem_used)
        except Exception:
            pass
        color = theme.score_color(score)
        self.score_lbl.setText(
            f"<div style='font-size: 26px; font-weight: 800; color: {color};'>{score}"
            f"<span style='font-size: 12px; font-weight: 500; color: {theme.TEXT_MUTED};'> / 100</span></div>"
            "<div style='font-size: 12px; margin-top: 2px;'>"
            + self._counts_html(crit, warn, len(info_recs))
            + "</div>"
        )
        details_html = self._details_html(crit_recs, warn_recs)
        self.score_details.setText(details_html)
        self.score_details.setVisible(bool(details_html))
        self.score_card.setToolTip(self._tooltip_html(crit_recs, warn_recs, info_recs))
        tone = "good" if score >= 85 else "warn" if score >= 60 else "bad"
        theme.set_prop(self.score_bar, "tone", tone)
        self.score_bar.setValue(score)

    @staticmethod
    def _counts_html(crit: int, warn: int, info_n: int = 0) -> str:
        sep = f"<span style='color: {theme.TEXT_MUTED};'> · </span>"
        parts = []
        if not crit and not warn:
            parts.append(f"<span style='color: {theme.SUCCESS}; font-weight: 700;'>{_('Kritik veya uyarı yok')}</span>")
        else:
            crit_color = theme.DANGER if crit else theme.TEXT_MUTED
            warn_color = theme.WARN if warn else theme.TEXT_MUTED
            parts.append(f"<span style='color: {crit_color}; font-weight: 700;'>{_('{n} kritik').format(n=crit)}</span>")
            parts.append(f"<span style='color: {warn_color}; font-weight: 700;'>{_('{n} uyarı').format(n=warn)}</span>")
        if info_n:
            parts.append(f"<span style='color: {theme.TEXT_MUTED};'>{_('{n} bilgi').format(n=info_n)}</span>")
        return sep.join(parts)

    @staticmethod
    def _details_html(crit_recs, warn_recs) -> str:
        """Kritik/uyarı önerilerini başlık + açıklama (neden?) olarak biçimlendirir."""
        items = [(r, theme.DANGER) for r in crit_recs] + [(r, theme.WARN) for r in warn_recs]
        parts = []
        for r, color in items[:_DETAIL_LIMIT]:
            parts.append(
                "<div style='margin-top: 5px;'>"
                f"<span style='color: {color}; font-weight: 800;'>●</span> "
                f"<span style='color: {theme.TEXT}; font-weight: 700; font-size: 12px;'>"
                f"{html.escape(r.title)}</span>"
                f"<div style='margin-left: 13px; margin-top: 1px; color: {theme.TEXT_MUTED};'>"
                f"{html.escape(r.rationale)}</div></div>"
            )
        extra = len(items) - _DETAIL_LIMIT
        if extra > 0:
            parts.append(
                f"<div style='margin-top: 4px; color: {theme.TEXT_MUTED};'>"
                f"{_('+{n} öneri daha…').format(n=extra)}</div>"
            )
        return "".join(parts)

    @staticmethod
    def _tooltip_html(crit_recs, warn_recs, info_recs) -> str:
        """Kart ipucu: tüm öneriler başlık + açıklama ile (zengin metin, satır kaydırmalı)."""
        parts = [
            f"<p style='margin: 0 0 4px 0;'>"
            f"{html.escape(_('Puan = 100 − 15×kritik − 5×uyarı. Ayrıntılar için tıklayın.'))}</p>"
        ]
        for heading, recs_list, color in (
            (_("Kritik:"), crit_recs, theme.DANGER),
            (_("Uyarılar:"), warn_recs, theme.WARN),
            (_("Bilgi:"), info_recs, theme.INFO),
        ):
            if not recs_list:
                continue
            parts.append(
                f"<p style='margin: 6px 0 0 0; color: {color}; font-weight: 700;'>{html.escape(heading)}</p>"
            )
            for r in recs_list:
                parts.append(
                    "<p style='margin: 3px 0 0 0;'>"
                    f"• <b>{html.escape(r.title)}</b><br/>{html.escape(r.rationale)}</p>"
                )
        return "<qt>" + "".join(parts) + "</qt>"
