"""Doctor sekmesi: sistem sağlık denetimi sonuçları ve JSON kopyalama."""
from __future__ import annotations

import html
import json

from PySide6.QtCore import Qt, QThread, Signal
from PySide6.QtWidgets import (
    QApplication,
    QFrame,
    QHBoxLayout,
    QLabel,
    QMessageBox,
    QPushButton,
    QScrollArea,
    QVBoxLayout,
    QWidget,
)

from abrekoptimizer.core import doctor, history
from abrekoptimizer.i18n import tr as _
from abrekoptimizer.ui import theme

_STATUS_ICON = {"ok": "✓", "warn": "!", "error": "✗", "info": "i"}
_STATUS_COLOR = {
    "ok": theme.SUCCESS,
    "warn": theme.WARN,
    "error": theme.DANGER,
    "info": theme.INFO,
}
_STATUS_LABEL = {"ok": "Tamam", "warn": "Uyarı", "error": "Hata", "info": "Bilgi"}


class DoctorWorker(QThread):
    done = Signal(object)
    failed = Signal(str)

    def run(self):
        try:
            self.done.emit(doctor.run_doctor())
        except Exception as e:  # noqa: BLE001
            self.failed.emit(str(e))


class DoctorTab(QWidget):
    def __init__(self):
        super().__init__()
        self._report: doctor.DoctorReport | None = None
        self._worker: DoctorWorker | None = None
        self._loaded = False
        self._dirty = True

        root = QVBoxLayout(self)
        root.setContentsMargins(12, 10, 12, 10)
        root.setSpacing(10)

        top = QHBoxLayout()
        title = QLabel(_("Doctor"))
        title.setProperty("role", "h2")
        top.addWidget(title)
        sub = QLabel(_("Sistem sağlık denetimi: eksikler, çakışmalar ve güvenlik kontrolleri"))
        sub.setProperty("role", "caption")
        top.addWidget(sub)
        top.addStretch(1)
        self.copy_btn = QPushButton(_("JSON kopyala"))
        self.copy_btn.setEnabled(False)
        self.copy_btn.clicked.connect(self._copy_json)
        top.addWidget(self.copy_btn)
        self.refresh_btn = QPushButton(_("Denetle"))
        theme.accent_button(self.refresh_btn)
        self.refresh_btn.clicked.connect(self.reload)
        top.addWidget(self.refresh_btn)
        root.addLayout(top)

        self.summary_lbl = QLabel(_("Henüz denetim çalıştırılmadı."))
        self.summary_lbl.setWordWrap(True)
        self.summary_lbl.setTextInteractionFlags(Qt.TextSelectableByMouse)
        root.addWidget(self.summary_lbl)

        self.scroll = QScrollArea()
        self.scroll.setWidgetResizable(True)
        self.scroll.setFrameShape(QScrollArea.NoFrame)
        self.container = QWidget()
        self.cards_layout = QVBoxLayout(self.container)
        self.cards_layout.setContentsMargins(0, 0, 4, 0)
        self.cards_layout.setSpacing(8)
        self.cards_layout.addStretch(1)
        self.scroll.setWidget(self.container)
        root.addWidget(self.scroll, 1)
        self._placeholder = QLabel(_("Denetim için 'Denetle' düğmesine basın."))
        self._placeholder.setProperty("role", "caption")
        self._placeholder.setAlignment(Qt.AlignCenter)
        self.cards_layout.insertWidget(0, self._placeholder)

    # ---------------------------------------------------------------- yaşam döngüsü
    def showEvent(self, event):
        super().showEvent(event)
        if not self._loaded and not (self._worker and self._worker.isRunning()):
            self.reload()

    def mark_dirty(self) -> None:
        """Sistem değiştiğinde bir sonraki görüntülemede yeniden denetle."""
        self._loaded = False
        self._dirty = True

    def reload(self) -> None:
        if self._worker and self._worker.isRunning():
            return
        from abrekoptimizer.core import gameopt as go

        go.clear_status_cache()
        self.refresh_btn.setEnabled(False)
        self.refresh_btn.setText(_("Denetleniyor..."))
        self._worker = DoctorWorker()
        self._worker.done.connect(self._render)
        self._worker.failed.connect(self._failed)
        self._worker.start()

    def _failed(self, msg: str) -> None:
        if self.sender() is not self._worker:
            return
        self._finish_loading()
        QMessageBox.warning(self, _("Hata"), _("Denetim çalıştırılamadı: {e}").format(e=msg))

    def _finish_loading(self) -> None:
        self.refresh_btn.setEnabled(True)
        self.refresh_btn.setText(_("Denetle"))

    # ---------------------------------------------------------------- render
    def _clear_cards(self) -> None:
        while self.cards_layout.count():
            item = self.cards_layout.takeAt(0)
            w = item.widget()
            if w is not None:
                w.deleteLater()

    def _render(self, report: doctor.DoctorReport) -> None:
        if self.sender() is not self._worker:
            return
        self._finish_loading()
        self._report = report
        self._loaded = True
        self._dirty = False
        self.copy_btn.setEnabled(True)
        history.record(
            "doctor",
            f"{report.ok_count} tamam, {report.warn_count} uyarı, {report.error_count} hata",
        )
        if report.error_count:
            head = _("Sistemde {n} hata bulundu.").format(n=report.error_count)
            color = theme.DANGER
        elif report.warn_count:
            head = _("Sistemde {n} uyarı var.").format(n=report.warn_count)
            color = theme.WARN
        else:
            head = _("Sistem sağlıklı görünüyor.")
            color = theme.SUCCESS
        self.summary_lbl.setText(
            f"<b style='color:{color}'>{html.escape(head)}</b> &nbsp; "
            + _("✓ {ok} tamam · ! {warn} uyarı · ✗ {err} hata · i {info} bilgi").format(
                ok=report.ok_count, warn=report.warn_count, err=report.error_count, info=report.info_count
            )
        )
        self._clear_cards()
        # Hatalar ve uyarılar üstte, sonra bilgi, en sonda tamam.
        order = {"error": 0, "warn": 1, "info": 2, "ok": 3}
        checks = sorted(report.checks, key=lambda c: order.get(c.status, 9))
        for check in checks:
            self.cards_layout.addWidget(self._make_card(check))
        self.cards_layout.addStretch(1)

    def _make_card(self, check: doctor.DoctorCheck) -> QFrame:
        color = _STATUS_COLOR.get(check.status, theme.TEXT_MUTED)
        card = QFrame()
        card.setStyleSheet(
            f"QFrame {{ background: {theme.BG_SOFT}; border: 1px solid {theme.BORDER_SOFT};"
            f" border-left: 4px solid {color}; border-radius: 8px; }}"
        )
        outer = QHBoxLayout(card)
        outer.setContentsMargins(12, 9, 12, 9)
        outer.setSpacing(10)

        badge = QLabel(_STATUS_ICON.get(check.status, "?"))
        badge.setFixedSize(26, 26)
        badge.setAlignment(Qt.AlignCenter)
        badge.setStyleSheet(
            f"background: {color}; color: #0b0d10; border-radius: 13px; font-weight: 700; border: none;"
        )
        outer.addWidget(badge, 0, Qt.AlignTop)

        col = QVBoxLayout()
        col.setSpacing(2)
        title_row = QHBoxLayout()
        title = QLabel(f"<b>{html.escape(check.title)}</b>")
        title.setTextFormat(Qt.RichText)
        title.setStyleSheet("background: transparent; border: none;")
        title_row.addWidget(title)
        tag = QLabel(_(_STATUS_LABEL.get(check.status, check.status)))
        tag.setStyleSheet(f"color: {color}; font-weight: 600; background: transparent; border: none;")
        title_row.addWidget(tag)
        title_row.addStretch(1)
        col.addLayout(title_row)

        detail = QLabel(html.escape(check.detail))
        detail.setWordWrap(True)
        detail.setTextFormat(Qt.PlainText)
        detail.setStyleSheet(f"color: {theme.TEXT_SOFT}; background: transparent; border: none;")
        col.addWidget(detail)
        if check.hint:
            hint = QLabel("→ " + check.hint)
            hint.setWordWrap(True)
            hint.setTextFormat(Qt.PlainText)
            hint.setStyleSheet(f"color: {color}; background: transparent; border: none;")
            col.addWidget(hint)
        outer.addLayout(col, 1)
        return card

    def _copy_json(self) -> None:
        if self._report is None:
            return
        cb = QApplication.clipboard()
        if cb is not None:
            cb.setText(self._report.to_json())
        self.copy_btn.setText(_("Kopyalandı ✓"))
        from PySide6.QtCore import QTimer
        QTimer.singleShot(1500, lambda: self.copy_btn.setText(_("JSON kopyala")) if self.copy_btn else None)

    # test/CLI yardımcıları
    @property
    def report(self) -> doctor.DoctorReport | None:
        return self._report

    def report_json(self) -> str:
        return json.dumps(self._report.to_dict(), ensure_ascii=False, indent=2) if self._report else ""


def doctor_row_count(tab: DoctorTab) -> int:
    """Testler için: kart sayısı."""
    lay = tab.cards_layout
    return sum(1 for i in range(lay.count()) if lay.itemAt(i).widget() is not None)
