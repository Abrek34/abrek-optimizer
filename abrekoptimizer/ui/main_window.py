"""Abrek Optimizer ana pencere - PySide6/Qt6."""
from __future__ import annotations

import contextlib
import json
import os
import platform
from pathlib import Path

from PySide6.QtCore import QByteArray
from PySide6.QtGui import QAction
from PySide6.QtWidgets import (
    QFrame,
    QHBoxLayout,
    QLabel,
    QMainWindow,
    QMessageBox,
    QStatusBar,
    QTabWidget,
    QVBoxLayout,
    QWidget,
)

from abrekoptimizer import __app_name__, __version__, i18n
from abrekoptimizer.core import applog
from abrekoptimizer.core.pkgmanager import PackageManager
from abrekoptimizer.i18n import tr as _
from abrekoptimizer.ui import theme
from abrekoptimizer.ui.autostart_tab import AutostartTab
from abrekoptimizer.ui.cleaner_tab import CleanerTab, ScanWorker
from abrekoptimizer.ui.disk_tab import DiskScanWorker, DiskTab
from abrekoptimizer.ui.game_tab import GameModeTab, GameStatusWorker
from abrekoptimizer.ui.games_tab import GamesTab
from abrekoptimizer.ui.history_tab import HistoryTab
from abrekoptimizer.ui.overview_tab import OverviewTab

# Sekmeler (ayrı modüllerden)
from abrekoptimizer.ui.packages_tab import PackageListWorker, PackagesTab
from abrekoptimizer.ui.perf_tab import PerfTab
from abrekoptimizer.ui.report_tab import BenchWorker, ReportTab

# Geriye dönük uyumluluk (eski import yolları)
from abrekoptimizer.ui.runtime import (
    CommandDialog,
    confirm_and_run,
    notify,
    run_in_app,
    run_in_terminal,
    shorten_detail,
)

__all__ = [
    "MainWindow",
    "PackagesTab", "PackageListWorker",
    "CleanerTab", "ScanWorker",
    "AutostartTab",
    "PerfTab",
    "GameModeTab", "GameStatusWorker",
    "GamesTab",
    "OverviewTab",
    "HistoryTab",
    "DiskTab", "DiskScanWorker",
    "ReportTab", "BenchWorker",
    "CommandDialog", "confirm_and_run", "notify", "run_in_app", "run_in_terminal", "shorten_detail",
]

_WINDOW_TITLE_KEY = "Abrek Optimizer — Sistem ve Oyun Performansı"
_UI_STATE_FILE = "ui.json"


def load_ui_state() -> dict:
    """Son oturumdan pencere geometrisi ve seçili sekme bilgisini okur."""
    try:
        data = json.loads((i18n.CONFIG_DIR / _UI_STATE_FILE).read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return {}
    return data if isinstance(data, dict) else {}


def save_ui_state(state: dict) -> None:
    """Arayüz durumunu atomik olarak ~/.config/abrek/ui.json dosyasına yazar."""
    try:
        i18n.CONFIG_DIR.mkdir(parents=True, exist_ok=True)
        path = i18n.CONFIG_DIR / _UI_STATE_FILE
        tmp = path.with_suffix(".tmp")
        tmp.write_text(json.dumps(state), encoding="utf-8")
        os.replace(tmp, path)
    except OSError:
        pass


def _cpu_model_short() -> str:
    """/proc/cpuinfo'dan kısa CPU adı (başlık çipleri için)."""
    try:
        text = Path("/proc/cpuinfo").read_text(errors="ignore")
    except OSError:
        return ""
    for line in text.splitlines():
        if line.lower().startswith("model name"):
            name = line.split(":", 1)[1].strip()
            name = name.replace("(R)", "").replace("(TM)", "").replace("CPU", "").strip()
            name = " ".join(name.split())
            if len(name) > 34:
                name = name[:33].rstrip() + "…"
            return name
    return ""


def system_chips() -> list[str]:
    """Başlık çubuğu için hızlı sistem bilgisi rozetleri."""
    chips: list[str] = []
    with contextlib.suppress(Exception):
        chips.append(f"{_('Kernel')} {platform.release()}")
    de = os.environ.get("XDG_CURRENT_DESKTOP", "").split(":")[0]
    if de.upper() == "KDE":
        de = "KDE Plasma"
    session = os.environ.get("XDG_SESSION_TYPE", "")
    if de or session:
        chips.append(f"{de} {session}".strip())
    cpu = _cpu_model_short()
    if cpu:
        chips.append(cpu)
    try:
        import psutil

        chips.append(f"{_('RAM')} {psutil.virtual_memory().total / (1024 ** 3):.1f} GB")
    except Exception:
        pass
    return chips


class MainWindow(QMainWindow):
    def __init__(self, pkgmgr: PackageManager):
        super().__init__()
        theme.apply_theme()
        self.pkgmgr = pkgmgr
        self.setWindowTitle(_(_WINDOW_TITLE_KEY))
        self.setWindowIcon(theme.app_icon())
        self.resize(1180, 780)
        self.setMinimumSize(980, 640)
        self._ui_state = load_ui_state()

        self.setCentralWidget(self._build_central())
        self._create_menu()
        self._restore_ui_state()

        sb = QStatusBar()
        self.setStatusBar(sb)
        sb.showMessage(self._status_message())

    # ------------------------------------------------------------ arayüz durumu
    def _restore_ui_state(self) -> None:
        geo = self._ui_state.get("geometry")
        if isinstance(geo, str) and geo:
            with contextlib.suppress(Exception):
                self.restoreGeometry(QByteArray.fromBase64(geo.encode("ascii")))
        tab = self._ui_state.get("tab")
        if isinstance(tab, int) and 0 <= tab < self.tabs.count():
            self.tabs.setCurrentIndex(tab)

    def _save_ui_state(self) -> None:
        try:
            geo = bytes(self.saveGeometry().toBase64()).decode("ascii")
        except Exception:
            geo = ""
        save_ui_state({"geometry": geo, "tab": self.tabs.currentIndex()})

    def _build_central(self) -> QWidget:
        central = QWidget()
        lay = QVBoxLayout(central)
        lay.setContentsMargins(10, 8, 10, 8)
        lay.setSpacing(8)
        lay.addWidget(self._build_header())
        self.tabs = self._build_tabs()
        lay.addWidget(self.tabs, 1)
        return central

    def _build_header(self) -> QWidget:
        header = QFrame()
        theme.make_card(header)
        lay = QHBoxLayout(header)
        lay.setContentsMargins(14, 10, 14, 10)
        lay.setSpacing(12)

        icon_lbl = QLabel()
        icon_lbl.setFixedSize(42, 42)
        icon_lbl.setStyleSheet("background: transparent;")
        icon = theme.app_icon()
        if not icon.isNull():
            icon_lbl.setPixmap(icon.pixmap(40, 40))
        lay.addWidget(icon_lbl)

        col = QVBoxLayout()
        col.setSpacing(0)
        title = QLabel(__app_name__)
        title.setProperty("role", "h1")
        subtitle = QLabel(f"{_('Sistem ve Oyun Performansı')} · v{__version__}")
        subtitle.setProperty("role", "caption")
        col.addWidget(title)
        col.addWidget(subtitle)
        lay.addLayout(col)
        lay.addStretch(1)

        chips = system_chips()
        if chips:
            rows = (QHBoxLayout(), QHBoxLayout())
            for r in rows:
                r.setSpacing(6)
                r.addStretch(1)
            for i, text in enumerate(chips):
                rows[i % 2].addWidget(theme.chip_label(text))
            chip_col = QVBoxLayout()
            chip_col.setSpacing(5)
            chip_col.addLayout(rows[0])
            chip_col.addLayout(rows[1])
            lay.addLayout(chip_col)
        return header

    def _build_tabs(self) -> QTabWidget:
        """Sekmeleri güncel dille kurar; dil değişiminde yeniden kullanılır."""
        tabs = QTabWidget()
        tabs.setObjectName("mainTabs")
        overview = OverviewTab()
        game = GameModeTab()
        overview.recommendations_requested.connect(lambda: self._open_recommendations(game))
        entries = [
            (overview, _("Özet"), "utilities-system-monitor", theme.ACCENT),
            (PackagesTab(self.pkgmgr), _("Paketler / Kaldırma"), "package-x-generic", theme.WARN),
            (CleanerTab(), _("Temizleme"), "user-trash", theme.SUCCESS),
            (AutostartTab(), _("Başlangıç"), "system-run", theme.VIOLET),
            (PerfTab(), _("Performans"), "utilities-system-monitor", theme.INFO),
            (game, _("Oyun Modu"), "applications-games", theme.ACCENT),
            (GamesTab(), _("Oyun Profilleri"), "input-gaming", theme.ACCENT),
            (DiskTab(), _("Disk Analizi"), "drive-harddisk", theme.WARN),
            (ReportTab(), _("Rapor"), "x-office-document", theme.INFO),
            (HistoryTab(), _("Geçmiş"), "document-open-recent", theme.TEXT_MUTED),
        ]
        for i, (widget, label, icon_name, color) in enumerate(entries):
            tabs.addTab(widget, theme.tab_icon(icon_name, color), label)
            key = (i + 1) % 10
            tabs.setTabToolTip(i, f"{label}  ·  Ctrl+{key}")
        return tabs

    def _open_recommendations(self, game_tab: GameModeTab) -> None:
        """Özet'teki sağlık kartından Oyun Modu → Öneriler sayfasına geçer."""
        idx = self.tabs.indexOf(game_tab)
        if idx >= 0:
            self.tabs.setCurrentIndex(idx)
        game_tab.open_recommendations()

    def _status_message(self) -> str:
        return f"{_('Paket yöneticisi')}: {self.pkgmgr.name}  |  {__app_name__} v{__version__}"

    def _create_menu(self):
        menu = self.menuBar()
        view_menu = menu.addMenu(_("Görünüm"))
        for i in range(self.tabs.count()):
            act = QAction(self.tabs.tabText(i), self)
            act.setShortcut(f"Ctrl+{(i + 1) % 10}")
            act.triggered.connect(lambda _checked=False, idx=i: self.tabs.setCurrentIndex(idx))
            view_menu.addAction(act)
        lang_menu = menu.addMenu(_("Dil"))
        for code, label in i18n.LANGUAGES.items():
            act = QAction(label, self)
            act.setCheckable(True)
            act.setChecked(i18n.current() == code)
            act.triggered.connect(lambda _checked=False, c=code: self._set_language(c))
            lang_menu.addAction(act)
        help_menu = menu.addMenu(_("Yardım"))
        about = QAction(_("Hakkında"), self)
        about.triggered.connect(self._about)
        help_menu.addAction(about)

    def _set_language(self, code: str):
        # Dili kaydet ve menü/sekmeleri yeniden kur: yeniden başlatma gerekmez.
        i18n.save(code)
        cur_tab = self.tabs.currentIndex()
        old = self.takeCentralWidget()
        if old:
            # Eski sekmelerdeki zamanlayıcı ve worker thread'lerini durdur
            for child in old.findChildren(QWidget):
                for attr in ("timer", "_status_timer"):
                    timer = getattr(child, attr, None)
                    if timer is not None:
                        timer.stop()
                for attr in ("_worker", "worker"):
                    worker = getattr(child, attr, None)
                    if worker and worker.isRunning():
                        worker.wait(10000)
        self.menuBar().clear()
        self.setCentralWidget(self._build_central())
        self._create_menu()
        if 0 <= cur_tab < self.tabs.count():
            self.tabs.setCurrentIndex(cur_tab)
        if old:
            old.deleteLater()
        self.setWindowTitle(_(_WINDOW_TITLE_KEY))
        self.statusBar().showMessage(self._status_message())
        QMessageBox.information(self, _("Bilgi"), _("Dil değiştirildi."))

    def _about(self):
        QMessageBox.about(
            self,
            _("Hakkında"),
            f"<b>{__app_name__}</b> v{__version__}<br/>{_('Abrek Optimizer / CachyOS bakım ve oyun performansı aracı.')}"
            f"<br/>Log: {applog.log_path()}",
        )

    def closeEvent(self, event):
        # Pencere durumu (geometri + seçili sekme) sonraki açılış için kaydedilir.
        self._save_ui_state()
        # Kapanırken zamanlayıcıları durdur (gizli pencerede yeni worker başlamasın) ve
        # arka plan okuma thread'lerinin bitmesini bekle; aksi halde Qt abort eder.
        for child in self.findChildren(QWidget):
            for attr in ("timer", "_status_timer"):
                timer = getattr(child, attr, None)
                if timer is not None:
                    timer.stop()
            for attr in ("_worker", "worker"):
                worker = getattr(child, attr, None)
                if worker and worker.isRunning():
                    worker.wait(10000)
        super().closeEvent(event)
