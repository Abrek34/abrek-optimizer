"""Sistem raporu ve MangoHud FPS karşılaştırma sekmesi."""
from __future__ import annotations

import contextlib
from pathlib import Path

from PySide6.QtCore import Qt, QThread, Signal
from PySide6.QtGui import QColor
from PySide6.QtWidgets import (
    QAbstractItemView,
    QComboBox,
    QFileDialog,
    QGridLayout,
    QHBoxLayout,
    QHeaderView,
    QLabel,
    QMessageBox,
    QPlainTextEdit,
    QPushButton,
    QTableWidget,
    QTableWidgetItem,
    QTabWidget,
    QTextEdit,
    QVBoxLayout,
    QWidget,
)

from abrekoptimizer.core import cleaner as cl
from abrekoptimizer.core import fpslog, history, trend
from abrekoptimizer.core import gameopt as go
from abrekoptimizer.core import perfmon as pm
from abrekoptimizer.i18n import tr as _
from abrekoptimizer.ui import theme
from abrekoptimizer.ui.game_tab import GameStatusWorker
from abrekoptimizer.ui.runtime import notify


class BenchWorker(QThread):
    done = Signal(dict)

    def run(self):
        import math
        import os
        import pathlib
        import tempfile
        import time
        res: dict = {}
        try:
            t0 = time.perf_counter()
            n = 0
            while time.perf_counter() - t0 < 2.0:
                n += int(math.factorial(20) % 9973 + math.sqrt(n + 1))
            res["cpu_score"] = n / (time.perf_counter() - t0)
        except Exception:
            res["cpu_score"] = 0.0
        try:
            buf = bytearray(50 * 1024 * 1024)
            t0 = time.perf_counter()
            for _i in range(5):
                _copy = buf[:]
            res["mem_gbps"] = 5 * len(buf) / (time.perf_counter() - t0) / 1e9
        except Exception:
            res["mem_gbps"] = 0.0
        try:
            p = pathlib.Path(tempfile.gettempdir()) / "abrek_bench.tmp"
            data = os.urandom(64 * 1024 * 1024)
            t0 = time.perf_counter()
            p.write_bytes(data)
            res["disk_mbps"] = len(data) / (time.perf_counter() - t0) / 1e6
            with contextlib.suppress(OSError):
                p.unlink()
        except Exception:
            res["disk_mbps"] = 0.0
        self.done.emit(res)


class FpsComparePanel(QWidget):
    """MangoHud CSV loglarını seçip ortalama FPS ve 1% low karşılaştırır."""

    ROWS = (
        "Ortalama FPS",
        "1% low FPS",
        "Minimum FPS",
        "Maksimum FPS",
        "Örnek sayısı",
        "Süre",
        "GPU yükü",
        "CPU yükü",
    )

    def __init__(self):
        super().__init__()
        self._last_comparison: fpslog.FpsComparison | None = None
        lay = QVBoxLayout(self)
        lay.setContentsMargins(4, 8, 4, 4)
        lay.setSpacing(10)

        info = QLabel(
            _(
                "MangoHud loglarını karşılaştırın: oyunu MangoHud ile (ör. başlatma seçeneğinde "
                "<code>mangohud %command%</code>) çalıştırıp MangoHud ayarlarında <code>output_folder</code> "
                "ve <code>log_interval</code> etkinleştirin. Oluşan CSV loglarını seçip ortalama FPS, "
                "1% low ve minimum FPS değişimini görün."
            )
        )
        info.setWordWrap(True)
        info.setTextFormat(Qt.RichText)
        info.setProperty("role", "caption")
        lay.addWidget(info)

        grid = QGridLayout()
        grid.setHorizontalSpacing(8)
        grid.setVerticalSpacing(6)
        grid.addWidget(QLabel(_("Önce (eski log):")), 0, 0)
        self.before_combo = QComboBox()
        self.before_combo.setSizeAdjustPolicy(QComboBox.AdjustToMinimumContentsLengthWithIcon)
        self.before_combo.setMinimumWidth(320)
        grid.addWidget(self.before_combo, 0, 1)
        self.before_browse = QPushButton(_("Gözat..."))
        self.before_browse.clicked.connect(lambda: self._browse(self.before_combo, _("Önceki MangoHud logu")))
        grid.addWidget(self.before_browse, 0, 2)

        grid.addWidget(QLabel(_("Sonra (yeni log):")), 1, 0)
        self.after_combo = QComboBox()
        self.after_combo.setSizeAdjustPolicy(QComboBox.AdjustToMinimumContentsLengthWithIcon)
        self.after_combo.setMinimumWidth(320)
        grid.addWidget(self.after_combo, 1, 1)
        self.after_browse = QPushButton(_("Gözat..."))
        self.after_browse.clicked.connect(lambda: self._browse(self.after_combo, _("Sonraki MangoHud logu")))
        grid.addWidget(self.after_browse, 1, 2)
        grid.setColumnStretch(1, 1)
        lay.addLayout(grid)

        row = QHBoxLayout()
        self.scan_btn = QPushButton(_("Logları tara"))
        self.scan_btn.clicked.connect(lambda: self.scan_logs(select_defaults=True))
        row.addWidget(self.scan_btn)
        self.compare_btn = QPushButton(_("Karşılaştır"))
        theme.accent_button(self.compare_btn)
        self.compare_btn.clicked.connect(self.compare_selected)
        row.addWidget(self.compare_btn)
        row.addStretch(1)
        lay.addLayout(row)

        self.summary_lbl = QLabel(_("İki log seçip 'Karşılaştır' düğmesine basın."))
        self.summary_lbl.setWordWrap(True)
        self.summary_lbl.setTextInteractionFlags(Qt.TextSelectableByMouse)
        lay.addWidget(self.summary_lbl)

        self.verdict_lbl = QLabel("")
        self.verdict_lbl.setWordWrap(True)
        self.verdict_lbl.setTextFormat(Qt.RichText)
        lay.addWidget(self.verdict_lbl)

        self.table = QTableWidget(len(self.ROWS), 4)
        self.table.setHorizontalHeaderLabels([_("Ölçüm"), _("Önce"), _("Sonra"), _("Değişim")])
        self.table.verticalHeader().setVisible(False)
        self.table.setEditTriggers(QAbstractItemView.NoEditTriggers)
        self.table.setSelectionBehavior(QAbstractItemView.SelectRows)
        self.table.setAlternatingRowColors(True)
        self.table.horizontalHeader().setSectionResizeMode(0, QHeaderView.ResizeToContents)
        self.table.horizontalHeader().setSectionResizeMode(1, QHeaderView.Stretch)
        self.table.horizontalHeader().setSectionResizeMode(2, QHeaderView.Stretch)
        self.table.horizontalHeader().setSectionResizeMode(3, QHeaderView.Stretch)
        for r, label in enumerate(self.ROWS):
            self.table.setItem(r, 0, QTableWidgetItem(_(label)))
        lay.addWidget(self.table, 1)

        self.scan_logs(select_defaults=True)

    # ------------------------------------------------------------ log seçimi
    @staticmethod
    def _label_for(path: Path) -> str:
        mtime = 0.0
        with contextlib.suppress(OSError):
            mtime = path.stat().st_mtime
        return f"{path.name}  ({fpslog.format_log_time(mtime)})"

    def _populate_combo(self, combo: QComboBox, logs: list[Path]) -> None:
        prev = combo.currentData()
        combo.blockSignals(True)
        combo.clear()
        if not logs:
            combo.addItem(_("— MangoHud logu bulunamadı —"), "")
        else:
            for p in logs:
                combo.addItem(self._label_for(p), str(p))
                combo.setItemData(combo.count() - 1, str(p), Qt.ToolTipRole)
            if prev:
                idx = combo.findData(prev)
                if idx >= 0:
                    combo.setCurrentIndex(idx)
        combo.blockSignals(False)

    def scan_logs(self, *, select_defaults: bool = False) -> list[Path]:
        prev_before = self._selected_path(self.before_combo)
        prev_after = self._selected_path(self.after_combo)
        logs = fpslog.find_logs()
        self._populate_combo(self.before_combo, logs)
        self._populate_combo(self.after_combo, logs)
        if logs and select_defaults:
            # Önceki seçimler yeni listede varsa korunur; yoksa en yeni log
            # "sonra", ondan bir önceki log "önce" olarak seçilir.
            paths = [str(p) for p in logs]
            after_idx = paths.index(prev_after) if prev_after in paths else 0
            self.after_combo.setCurrentIndex(after_idx)
            if prev_before in paths and (prev_before != prev_after or paths.index(prev_before) != after_idx):
                before_idx = paths.index(prev_before)
            elif len(logs) >= 2:
                before_idx = 1 if after_idx == 0 else 0
            else:
                before_idx = 0
            self.before_combo.setCurrentIndex(before_idx)
        return logs

    def _browse(self, combo: QComboBox, title: str) -> None:
        start = ""
        current = combo.currentData()
        if current:
            start = str(Path(current).parent)
        path, _filter = QFileDialog.getOpenFileName(
            self, title, start, _("MangoHud CSV (*.csv);;Tüm dosyalar (*)")
        )
        if not path:
            return
        idx = combo.findData(path)
        if idx < 0:
            combo.addItem(self._label_for(Path(path)), path)
            idx = combo.count() - 1
            combo.setItemData(idx, path, Qt.ToolTipRole)
        combo.setCurrentIndex(idx)

    @staticmethod
    def _selected_path(combo: QComboBox) -> str:
        data = combo.currentData()
        return str(data) if data else ""

    def compare_selected(self) -> fpslog.FpsComparison | None:
        before = self._selected_path(self.before_combo)
        after = self._selected_path(self.after_combo)
        if not before or not after:
            QMessageBox.warning(
                self, _("Eksik seçim"),
                _("Önce ve sonra için iki MangoHud CSV logu seçin. 'Logları tara' veya 'Gözat...' kullanın."),
            )
            return None
        return self.compare_paths(before, after)

    def compare_paths(self, before: str, after: str) -> fpslog.FpsComparison | None:
        try:
            st_before = fpslog.parse_file(before)
            st_after = fpslog.parse_file(after)
            cmp = fpslog.compare(st_before, st_after)
        except fpslog.FpsLogError as e:
            self._clear_result()
            QMessageBox.warning(self, _("Log okunamadı"), str(e))
            return None
        self._last_comparison = cmp
        self._render_comparison(cmp)
        history.record(
            "fps_karsilastirma",
            f"{Path(before).name} → {Path(after).name}: ort {cmp.avg_pct:+.1f}%, 1% low {cmp.low_pct:+.1f}%",
        )
        return cmp

    def _clear_result(self) -> None:
        self._last_comparison = None
        for r in range(len(self.ROWS)):
            for c in range(1, 4):
                self.table.setItem(r, c, QTableWidgetItem("—"))
        self.verdict_lbl.setText("")

    @staticmethod
    def _delta_item(delta: float, pct: float | None = None) -> QTableWidgetItem:
        if pct is not None:
            text = f"{delta:+.1f} ({pct:+.1f}%)"
            significant = abs(pct) >= 0.5
            pct_value = pct
        else:
            text = f"{delta:+.1f}"
            significant = abs(delta) >= 0.01
            pct_value = delta
        item = QTableWidgetItem(text)
        color = (theme.SUCCESS if pct_value > 0 else theme.DANGER) if significant else theme.TEXT_MUTED
        item.setForeground(QColor(color))
        return item

    def _render_comparison(self, cmp: fpslog.FpsComparison) -> None:
        b, a = cmp.before, cmp.after
        self.summary_lbl.setText(
            _("Önce: {b} ({bn} örnek, {bd:.1f} sn)  →  Sonra: {a} ({an} örnek, {ad:.1f} sn)").format(
                b=Path(b.source).name or "—", bn=b.samples, bd=b.duration_s,
                a=Path(a.source).name or "—", an=a.samples, ad=a.duration_s,
            )
        )
        if cmp.low_pct >= 3.0 and cmp.avg_pct >= 3.0:
            color = theme.SUCCESS
        elif cmp.avg_pct <= -3.0 or cmp.low_pct <= -3.0:
            color = theme.DANGER
        elif cmp.avg_pct >= 1.0 or cmp.low_pct >= 3.0:
            color = theme.SUCCESS
        else:
            color = theme.TEXT_MUTED
        self.verdict_lbl.setText(
            f"<b>{_('Sonuç')}:</b> <span style='color:{color}'><b>{html_escape(_(cmp.verdict))}</b></span> "
            f"&nbsp;—&nbsp; {_('Ortalama')} {cmp.avg_pct:+.1f}% &nbsp;·&nbsp; {_('1% low')} {cmp.low_pct:+.1f}%"
        )

        def put(row: int, before_txt: str, after_txt: str, delta_item: QTableWidgetItem) -> None:
            self.table.setItem(row, 1, QTableWidgetItem(before_txt))
            self.table.setItem(row, 2, QTableWidgetItem(after_txt))
            self.table.setItem(row, 3, delta_item)

        put(0, f"{b.avg_fps:.1f}", f"{a.avg_fps:.1f}", self._delta_item(cmp.avg_delta, cmp.avg_pct))
        put(1, f"{b.low_1_fps:.1f}", f"{a.low_1_fps:.1f}", self._delta_item(cmp.low_delta, cmp.low_pct))
        put(2, f"{b.min_fps:.1f}", f"{a.min_fps:.1f}", self._delta_item(cmp.min_delta, cmp.min_pct))
        put(
            3, f"{b.max_fps:.1f}", f"{a.max_fps:.1f}",
            self._delta_item(a.max_fps - b.max_fps, fpslog._pct(b.max_fps, a.max_fps)),
        )
        put(
            4, str(b.samples), str(a.samples),
            QTableWidgetItem(f"{a.samples - b.samples:+d}"),
        )
        put(
            5, f"{b.duration_s:.1f} sn", f"{a.duration_s:.1f} sn",
            QTableWidgetItem(f"{a.duration_s - b.duration_s:+.1f} sn"),
        )
        for row, bv, av in ((6, b.gpu_load, a.gpu_load), (7, b.cpu_load, a.cpu_load)):
            if bv is not None and av is not None:
                put(
                    row, f"{bv:.1f}%", f"{av:.1f}%",
                    self._delta_item(av - bv, fpslog._pct(bv, av) if bv > 0 else None),
                )
            elif bv is None and av is None:
                put(row, "—", "—", QTableWidgetItem("—"))
            else:
                put(
                    row,
                    f"{bv:.1f}%" if bv is not None else "—",
                    f"{av:.1f}%" if av is not None else "—",
                    QTableWidgetItem("—"),
                )

    @property
    def last_comparison(self) -> fpslog.FpsComparison | None:
        return self._last_comparison


def html_escape(text: str) -> str:
    return (text or "").replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;")


class ReportTab(QWidget):
    def __init__(self):
        super().__init__()
        outer = QVBoxLayout(self)
        outer.setContentsMargins(0, 0, 0, 0)
        self.inner_tabs = QTabWidget()
        outer.addWidget(self.inner_tabs)

        # --- Sistem raporu
        report = QWidget()
        layout = QVBoxLayout(report)
        self.view = QTextEdit()
        self.view.setReadOnly(True)
        layout.addWidget(self.view, 1)
        row = QHBoxLayout()
        btn = QPushButton(_("Raporu yenile"))
        btn.clicked.connect(self.reload)
        row.addWidget(btn)
        self.bench_btn = QPushButton(_("Benchmark çalıştır (~8sn)"))
        self.bench_btn.clicked.connect(self.run_bench)
        row.addWidget(self.bench_btn)
        self.export_btn = QPushButton(_("Raporu kaydet..."))
        self.export_btn.clicked.connect(self._export)
        row.addWidget(self.export_btn)
        row.addStretch(1)
        layout.addLayout(row)
        self.bench_log = QPlainTextEdit()
        self.bench_log.setReadOnly(True)
        self.bench_log.setMaximumHeight(110)
        self.bench_log.setPlaceholderText(_("Benchmark sonuçları burada görünür..."))
        layout.addWidget(self.bench_log)
        self.inner_tabs.addTab(report, _("Sistem Raporu"))

        # --- MangoHud FPS karşılaştırma
        self.fps_panel = FpsComparePanel()
        self.inner_tabs.addTab(self.fps_panel, _("FPS Karşılaştırma (MangoHud)"))

        self._worker = None
        self._bench_worker = None
        self.reload()

    def run_bench(self):
        if self._bench_worker and self._bench_worker.isRunning():
            return
        self.bench_btn.setEnabled(False)
        self.bench_log.appendPlainText(_("Benchmark başladı..."))
        self._bench_worker = BenchWorker()
        self._bench_worker.done.connect(self._bench_done)
        self._bench_worker.start()

    def _bench_done(self, res: dict):
        if self.sender() is not self._bench_worker:
            return
        self.bench_log.appendPlainText(
            _("CPU ~{cpu:,.0f} op/s | Bellek kopyalama ~{mem:.1f} GB/s | Disk yazma ~{disk:.0f} MB/s").format(
                cpu=res["cpu_score"], mem=res["mem_gbps"], disk=res["disk_mbps"])
        )
        history.record("benchmark", f"cpu={res['cpu_score']:.0f} mem={res['mem_gbps']:.1f}GB/s disk={res['disk_mbps']:.0f}MB/s")
        self.bench_btn.setEnabled(True)

    def reload(self):
        if self._worker and self._worker.isRunning():
            return
        self._worker = GameStatusWorker()
        self._worker.done.connect(self._render)
        self._worker.failed.connect(lambda m: self.view.setHtml(f"<b>{_('Hata')}:</b> {m}"))
        self._worker.start()

    def _export(self):
        path, _filter = QFileDialog.getSaveFileName(
            self, _("Raporu kaydet"), "abrek-rapor.html", "HTML (*.html);;Text (*.txt)")
        if not path:
            return
        try:
            if path.endswith(".txt"):
                import re
                txt = re.sub(r"<[^>]+>", "", self.view.toHtml())
                Path(path).write_text(txt, encoding="utf-8")
            else:
                Path(path).write_text(self.view.toHtml(), encoding="utf-8")
            history.record("rapor_kayit", path)
            notify(_("Rapor kaydedildi"), path)
        except OSError as e:
            QMessageBox.warning(self, _("Hata"), str(e))

    def _render(self, st):
        if self.sender() is not self._worker:
            return
        import datetime
        now = datetime.datetime.now().strftime("%Y-%m-%d %H:%M")
        try:
            recs = go.recommended_for_competitive_fps(st)
        except Exception:
            recs = []
        crit = [r for r in recs if r.severity == "critical"]
        warn = [r for r in recs if r.severity == "warn"]
        score = max(0, 100 - 15 * len(crit) - 5 * len(warn))
        try:
            s = pm.snapshot()
            disk_free = s.disk_total - s.disk_used
            disk_txt = f"{cl.human_size(s.disk_used)} / {cl.human_size(s.disk_total)} (boş: {cl.human_size(disk_free)})"
            mem_txt = f"{cl.human_size(s.mem_used)} / {cl.human_size(s.mem_total)}"
        except Exception:
            disk_txt = mem_txt = "—"
        last = history.entries(limit=8)
        hist_html = "".join(
            f"<li>{datetime.datetime.fromtimestamp(e.get('ts', 0)).strftime('%m-%d %H:%M')} — "
            f"{e.get('action', '')} {e.get('detail', '')}</li>" for e in last
        ) or f"<li>{_('(kayıt yok)')}</li>"
        rec_html = "".join(
            f"<li><b>[{r.severity}]</b> {r.title}</li>" for r in recs[:8]
        ) or f"<li>{_('✓ Öneri yok — sistem optimize görünüyor.')}</li>"
        trend_samples = trend.samples(limit=6)
        trend_html = "".join(
            f"<li>{datetime.datetime.fromtimestamp(e['ts']).strftime('%m-%d %H:%M')} — "
            f"skor {e.get('score', '?')}/100, disk {cl.human_size(e.get('disk_used', 0))}</li>"
            for e in reversed(trend_samples)
        ) or f"<li>{_('(henüz örnek yok)')}</li>"
        self.view.setHtml(f"""
        <h2>Abrek Optimizer — {_('Sistem Raporu')} ({now})</h2>
        <h3>{_('Özet')}</h3>
        <p><b>{_('Sağlık skoru')}:</b> {score}/100 &nbsp;|&nbsp;
           <b>{_('Kernel')}:</b> {st.kernel} &nbsp;|&nbsp;
           <b>{_('Governor')}:</b> {st.cpu_governor} &nbsp;|&nbsp;
           <b>{_('Güç profili')}:</b> {st.power_profile}</p>
        <p><b>{_('RAM')}:</b> {mem_txt} &nbsp;|&nbsp; <b>{_('Disk')}:</b> {disk_txt} &nbsp;|&nbsp;
           <b>zram:</b> {'✓' if st.zram_active else '✗'} &nbsp;|&nbsp;
           <b>{_('TCP')}:</b> {st.tcp_cc}/{st.tcp_qdisc} &nbsp;|&nbsp;
           <b>scx:</b> {st.scx_running or _('(kapalı)')}</p>
        <h3>{_('Öneriler')} ({len(recs)})</h3><ul>{rec_html}</ul>
        <h3>{_('Trend (son örnekler)')}</h3><ul>{trend_html}</ul>
        <h3>{_('Son işlemler')}</h3><ul>{hist_html}</ul>
        """)
