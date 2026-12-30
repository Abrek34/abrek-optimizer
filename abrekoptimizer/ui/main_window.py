"""Abrek Optimizer ana pencere - PySide6/Qt6."""
from __future__ import annotations

import contextlib
import html
import json
import os
import platform
from pathlib import Path

from PySide6.QtCore import QByteArray, Qt, QThread, QTimer, QUrl, Signal
from PySide6.QtGui import QAction, QDesktopServices, QKeySequence
from PySide6.QtWidgets import (
    QFrame,
    QHBoxLayout,
    QLabel,
    QMainWindow,
    QMessageBox,
    QPushButton,
    QStatusBar,
    QTabWidget,
    QVBoxLayout,
    QWidget,
)

from abrekoptimizer import __app_name__, __version__, i18n
from abrekoptimizer.core import applog, update
from abrekoptimizer.core.games import library as games_library
from abrekoptimizer.core.pkgmanager import PackageManager
from abrekoptimizer.i18n import tr as _
from abrekoptimizer.ui import theme
from abrekoptimizer.ui.autostart_tab import AutostartTab
from abrekoptimizer.ui.cleaner_tab import CleanerTab, ScanWorker
from abrekoptimizer.ui.disk_tab import DiskScanWorker, DiskTab
from abrekoptimizer.ui.doctor_tab import DoctorTab
from abrekoptimizer.ui.game_tab import GameModeTab, GameStatusWorker
from abrekoptimizer.ui.games_tab import GamesTab
from abrekoptimizer.ui.history_tab import HistoryTab
from abrekoptimizer.ui.overview_tab import OverviewTab

# Sekmeler (ayrı modüllerden)
from abrekoptimizer.ui.packages_tab import PackageListWorker, PackagesTab
from abrekoptimizer.ui.perf_tab import PerfTab
from abrekoptimizer.ui.quick_search import QuickSearchDialog, SearchEntry
from abrekoptimizer.ui.report_tab import BenchWorker, ReportTab

# Geriye dönük uyumluluk (eski import yolları)
from abrekoptimizer.ui.runtime import (
    CommandDialog,
    confirm_and_run,
    notify,
    run_in_app,
    run_in_terminal,
    shorten_detail,
    signals,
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
    "DoctorTab",
    "UpdateWorker",
    "CommandDialog", "confirm_and_run", "notify", "run_in_app", "run_in_terminal", "shorten_detail",
]

_WINDOW_TITLE_KEY = "Abrek Optimizer — Sistem ve Oyun Performansı"
_UI_STATE_FILE = "ui.json"


def tab_shortcut(index: int) -> str:
    """Sekme sırasına göre klavye kısayolu (ilk 10 sekme Ctrl+1..9, Ctrl+0)."""
    if 0 <= index < 9:
        return f"Ctrl+{index + 1}"
    if index == 9:
        return "Ctrl+0"
    if index == 10:
        return "Ctrl+Shift+D"
    return f"Ctrl+Alt+{index + 1}"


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


class UpdateWorker(QThread):
    """Arka planda GitHub Releases güncelleme denetimi."""

    checked = Signal(object, object)  # (newer | None, latest)
    failed = Signal(str)

    def __init__(self, *, manual: bool = True, parent=None):
        super().__init__(parent)
        self.manual = manual

    def run(self) -> None:
        try:
            newer, latest = update.check_for_update()
            self.checked.emit(newer, latest)
        except Exception as e:  # noqa: BLE001
            self.failed.emit(str(e))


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
        self._update_worker: UpdateWorker | None = None
        self._quick_search_dialog: QuickSearchDialog | None = None

        self.setCentralWidget(self._build_central())
        self._create_menu()
        self._restore_ui_state()

        sb = QStatusBar()
        self.setStatusBar(sb)
        sb.showMessage(self._status_message())

        signals.command_finished.connect(self._on_command_finished)
        QTimer.singleShot(300, self._maybe_check_updates)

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

        self.search_btn = QPushButton(_("Ara...  Ctrl+K"))
        self.search_btn.setObjectName("quickSearchButton")
        self.search_btn.setToolTip(_("Sekmeler, oyunlar ve komutlar arasında hızlı arama (Ctrl+K)"))
        self.search_btn.clicked.connect(self.open_quick_search)
        lay.addWidget(self.search_btn)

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
            (DoctorTab(), _("Doctor"), "emblem-system", theme.INFO),
        ]
        for i, (widget, label, icon_name, color) in enumerate(entries):
            tabs.addTab(widget, theme.tab_icon(icon_name, color), label)
            tabs.setTabToolTip(i, f"{label}  ·  {tab_shortcut(i)}")
        return tabs

    def _open_recommendations(self, game_tab: GameModeTab) -> None:
        """Özet'teki sağlık kartından Oyun Modu → Öneriler sayfasına geçer."""
        idx = self.tabs.indexOf(game_tab)
        if idx >= 0:
            self.tabs.setCurrentIndex(idx)
        game_tab.open_recommendations()

    def _status_message(self) -> str:
        return f"{_('Paket yöneticisi')}: {self.pkgmgr.name}  |  {__app_name__} v{__version__}"

    # ------------------------------------------------------------ menüler
    def _create_menu(self):
        menu = self.menuBar()
        view_menu = menu.addMenu(_("Görünüm"))
        for i in range(self.tabs.count()):
            act = QAction(self.tabs.tabText(i), self)
            act.setShortcut(QKeySequence(tab_shortcut(i)))
            act.triggered.connect(lambda _checked=False, idx=i: self.tabs.setCurrentIndex(idx))
            view_menu.addAction(act)
            if i == min(9, self.tabs.count() - 1):
                view_menu.addSeparator()
        self._quick_search_action = QAction(_("Hızlı ara..."), self)
        self._quick_search_action.setShortcut(QKeySequence("Ctrl+K"))
        self._quick_search_action.triggered.connect(self.open_quick_search)
        view_menu.addAction(self._quick_search_action)

        lang_menu = menu.addMenu(_("Dil"))
        for code, label in i18n.LANGUAGES.items():
            act = QAction(label, self)
            act.setCheckable(True)
            act.setChecked(i18n.current() == code)
            act.triggered.connect(lambda _checked=False, c=code: self._set_language(c))
            lang_menu.addAction(act)

        help_menu = menu.addMenu(_("Yardım"))
        self._update_toggle_action = QAction(_("Güncelleme denetimini aç (GitHub Releases)"), self)
        self._update_toggle_action.setCheckable(True)
        self._update_toggle_action.setChecked(update.update_check_enabled())
        self._update_toggle_action.setToolTip(
            _("Açıkken uygulama başlangıcında en fazla günde bir kez GitHub Releases denetlenir. Varsayılan: kapalı.")
        )
        self._update_toggle_action.toggled.connect(self._on_update_toggle)
        help_menu.addAction(self._update_toggle_action)
        self._update_now_action = QAction(_("Güncellemeleri denetle"), self)
        self._update_now_action.triggered.connect(lambda: self.check_updates(manual=True))
        help_menu.addAction(self._update_now_action)
        help_menu.addSeparator()
        about = QAction(_("Hakkında"), self)
        about.triggered.connect(self._about)
        help_menu.addAction(about)

    # ------------------------------------------------------------ güncellemeler
    def _on_update_toggle(self, checked: bool) -> None:
        update.set_update_check_enabled(bool(checked))
        if self.statusBar():
            self.statusBar().showMessage(
                _("Güncelleme denetimi açıldı.") if checked else _("Güncelleme denetimi kapatıldı."),
                4000,
            )
        if checked:
            self.check_updates(manual=True)

    def _maybe_check_updates(self) -> None:
        if update.should_auto_check():
            self.check_updates(manual=False)

    def check_updates(self, manual: bool = True) -> None:
        if self._update_worker is not None and self._update_worker.isRunning():
            if manual:
                self.statusBar().showMessage(_("Güncelleme denetimi zaten çalışıyor..."), 3000)
            return
        worker = UpdateWorker(manual=manual, parent=self)
        worker.checked.connect(self._on_update_checked)
        worker.failed.connect(self._on_update_failed)
        self._update_worker = worker
        if manual:
            self.statusBar().showMessage(_("Güncelleme denetleniyor..."))
        worker.start()

    def _on_update_checked(self, newer, latest) -> None:
        if self.sender() is not self._update_worker:
            return
        manual = bool(self._update_worker and self._update_worker.manual)
        if newer is not None:
            self.statusBar().showMessage(_("Yeni sürüm mevcut: {tag}").format(tag=newer.tag), 8000)
            box = QMessageBox(self)
            box.setIcon(QMessageBox.Information)
            box.setWindowTitle(_("Güncelleme mevcut"))
            box.setTextFormat(Qt.RichText)
            box.setText(
                f"<b>{_('Yeni sürüm mevcut')}: {html.escape(newer.tag)}</b><br>"
                f"{_('Mevcut sürüm')}: v{html.escape(__version__)}"
            )
            notes = (newer.notes or "").strip()
            if notes:
                box.setInformativeText(notes[:600] + ("…" if len(notes) > 600 else ""))
            open_btn = box.addButton(_("Sürüm sayfasını aç"), QMessageBox.AcceptRole)
            box.addButton(_("Kapat"), QMessageBox.RejectRole)
            if manual:
                box.exec()
                if box.clickedButton() is open_btn:
                    QDesktopServices.openUrl(QUrl(newer.url))
            else:
                box.setAttribute(Qt.WA_DeleteOnClose, True)
                box.buttonClicked.connect(
                    lambda btn, url=newer.url, ob=open_btn: QDesktopServices.openUrl(QUrl(url)) if btn is ob else None
                )
                box.open()
        elif manual:
            QMessageBox.information(
                self, _("Güncelleme yok"),
                _("Güncel sürümü kullanıyorsunuz (en son: {tag}).").format(tag=latest.tag),
            )
        else:
            self.statusBar().showMessage(_("Güncelleme yok (en son: {tag}).").format(tag=latest.tag), 4000)

    def _on_update_failed(self, msg: str) -> None:
        if self.sender() is not self._update_worker:
            return
        manual = bool(self._update_worker and self._update_worker.manual)
        if manual:
            QMessageBox.warning(self, _("Güncelleme denetlenemedi"), msg)
        else:
            self.statusBar().showMessage(_("Güncelleme denetimi başarısız: {e}").format(e=msg), 5000)

    # ------------------------------------------------------------ hızlı arama
    def _search_entries(self) -> list[SearchEntry]:
        entries: list[SearchEntry] = []
        for i in range(self.tabs.count()):
            label = self.tabs.tabText(i)
            entries.append(SearchEntry(
                title=label,
                subtitle=_("Sekme · {sc}").format(sc=tab_shortcut(i)),
                category=_("Sayfalar"),
                keywords=f"sekme tab {label}",
                action=lambda idx=i: self.tabs.setCurrentIndex(idx),
            ))
        # Alt sekmeler (Oyun Modu, Rapor, vb.)
        for i in range(self.tabs.count()):
            widget = self.tabs.widget(i)
            inner = getattr(widget, "subtabs", None) or getattr(widget, "inner_tabs", None)
            if inner is None:
                continue
            group_title = self.tabs.tabText(i)
            for j in range(inner.count()):
                sub_label = inner.tabText(j)
                entries.append(SearchEntry(
                    title=sub_label,
                    subtitle=group_title,
                    category=_("Alt sayfa"),
                    keywords=f"{group_title} {sub_label}",
                    action=lambda idx=i, sub=inner, k=j: (
                        self.tabs.setCurrentIndex(idx), sub.setCurrentIndex(k)
                    ),
                ))
        # Oyun profilleri
        for g in games_library.all_games():
            entries.append(SearchEntry(
                title=g.name,
                subtitle=f"{_('Oyun profili')} · AppID {g.steam_appid}",
                category=_("Oyunlar"),
                keywords=f"{g.id} {g.steam_appid} {g.mode} {' '.join(g.tags)} {g.summary}",
                action=lambda gid=g.id: self._open_game(gid),
            ))
        # Hızlı komutlar
        entries.append(SearchEntry(
            title=_("Güncellemeleri denetle"),
            subtitle=_("GitHub Releases"),
            category=_("Komutlar"),
            keywords="update güncelleme github releases sürüm",
            action=lambda: self.check_updates(manual=True),
        ))
        entries.append(SearchEntry(
            title=_("Doctor denetimini çalıştır"),
            subtitle=_("Sistem sağlık denetimi"),
            category=_("Komutlar"),
            keywords="doctor sağlık denetim kontrol health",
            action=self._open_doctor,
        ))
        entries.append(SearchEntry(
            title=_("Güncelleme denetimini aç/kapat"),
            subtitle=_("Ayarlar"),
            category=_("Komutlar"),
            keywords="güncelleme update ayar toggle github",
            action=self._toggle_update_from_search,
        ))
        return entries

    def _toggle_update_from_search(self) -> None:
        if hasattr(self, "_update_toggle_action"):
            self._update_toggle_action.toggle()

    def _open_game(self, game_id: str) -> None:
        for i in range(self.tabs.count()):
            widget = self.tabs.widget(i)
            if isinstance(widget, GamesTab):
                self.tabs.setCurrentIndex(i)
                widget.select_game(game_id)
                return

    def _open_doctor(self) -> None:
        for i in range(self.tabs.count()):
            widget = self.tabs.widget(i)
            if isinstance(widget, DoctorTab):
                self.tabs.setCurrentIndex(i)
                if widget.report is None and not (widget._worker and widget._worker.isRunning()):
                    widget.reload()
                return

    def create_quick_search_dialog(self) -> QuickSearchDialog:
        return QuickSearchDialog(self, self._search_entries())

    def open_quick_search(self) -> None:
        dlg = self.create_quick_search_dialog()
        self._quick_search_dialog = dlg
        dlg.exec()

    # ------------------------------------------------------------ işlem tamamlandı
    def _on_command_finished(self, ok: bool) -> None:
        if not hasattr(self, "tabs") or self.statusBar() is None:
            return
        self.statusBar().showMessage(
            _("İşlem tamamlandı.") if ok else _("İşlem hata ile durdu."), 5000
        )
        from abrekoptimizer.core import gameopt as go

        go.clear_status_cache()
        current = self.tabs.currentWidget()
        if isinstance(current, DoctorTab):
            current.mark_dirty()
            current.reload()
        elif current is not None:
            if hasattr(current, "reload_status"):
                current.reload_status()
            elif hasattr(current, "reload"):
                current.reload()
        for i in range(self.tabs.count()):
            widget = self.tabs.widget(i)
            if widget is not current and isinstance(widget, DoctorTab) and widget.report is not None:
                widget.mark_dirty()

    # ------------------------------------------------------------ dil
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
        if self._update_worker is not None and self._update_worker.isRunning():
            self._update_worker.wait(10000)
        super().closeEvent(event)
