"""Abrek Optimizer — koyu tema, palet, global QSS ve ikon yardımcıları."""
from __future__ import annotations

import contextlib
from pathlib import Path
from string import Template

from PySide6.QtCore import QRectF, Qt
from PySide6.QtGui import QColor, QIcon, QPainter, QPalette, QPen, QPixmap
from PySide6.QtWidgets import QApplication, QPushButton, QWidget

# ---------------------------------------------------------------------------
# Palet
# ---------------------------------------------------------------------------

BG = "#12141b"
BG_SOFT = "#161923"
PANEL = "#1a1e2a"
PANEL_ALT = "#232938"
INPUT_BG = "#10131a"
BORDER = "#2c3447"
BORDER_SOFT = "#232a3a"
TEXT = "#e8ecf5"
TEXT_SOFT = "#c3cad9"
TEXT_MUTED = "#8f9bb3"
TEXT_DIM = "#5f6b82"
ACCENT = "#3daee9"
ACCENT_HOVER = "#63c1f1"
ACCENT_DEEP = "#1d7fb8"
SUCCESS = "#34d399"
WARN = "#fbbf24"
DANGER = "#f87171"
VIOLET = "#a78bfa"
INFO = "#60a5fa"

_THEME_PROP = "_abrek_theme_applied"


def mix(c1: str, c2: str, t: float) -> str:
    """c1 rengini c2 üzerine t (0..1) oranında karıştırır; hex döner."""
    a = QColor(c1)
    b = QColor(c2)
    t = max(0.0, min(1.0, t))
    r = round(a.red() * (1 - t) + b.red() * t)
    g = round(a.green() * (1 - t) + b.green() * t)
    bl = round(a.blue() * (1 - t) + b.blue() * t)
    return f"#{r:02x}{g:02x}{bl:02x}"


ACCENT_DISABLED = mix(ACCENT, BG, 0.70)
DANGER_DISABLED = mix(DANGER, BG, 0.65)


def score_color(score: int) -> str:
    if score >= 85:
        return SUCCESS
    if score >= 60:
        return WARN
    return DANGER


# ---------------------------------------------------------------------------
# QSS
# ---------------------------------------------------------------------------

_QSS = Template(
    """
* {
    font-size: 13px;
}
QMainWindow, QDialog {
    background: $BG;
}
QWidget {
    color: $TEXT;
}
QToolTip {
    background: $PANEL_ALT;
    color: $TEXT;
    border: 1px solid $BORDER;
    padding: 4px 7px;
    border-radius: 6px;
}
QWidget[card="true"] {
    background: $PANEL;
    border: 1px solid $BORDER;
    border-radius: 12px;
}
QLabel {
    background: transparent;
}
QLabel[role="h1"] {
    font-size: 21px;
    font-weight: 800;
    color: $TEXT;
}
QLabel[role="h2"] {
    font-size: 15px;
    font-weight: 700;
    color: $TEXT;
}
QLabel[role="muted"] {
    color: $TEXT_MUTED;
}
QLabel[role="accent"] {
    color: $ACCENT;
    font-weight: 600;
}
QLabel[role="caption"] {
    color: $TEXT_MUTED;
    font-size: 12px;
}
QLabel[chip="true"] {
    background: $PANEL_ALT;
    border: 1px solid $BORDER;
    border-radius: 11px;
    padding: 4px 10px;
    color: $TEXT_SOFT;
    font-size: 12px;
    font-weight: 500;
}
QLabel[pill="true"] {
    border-radius: 9px;
    padding: 2px 9px;
    font-size: 11px;
    font-weight: 700;
}

/* ---------------- Menü / durum çubuğu ---------------- */
QMenuBar {
    background: $BG;
    border-bottom: 1px solid $BORDER_SOFT;
    padding: 2px 6px;
}
QMenuBar::item {
    background: transparent;
    padding: 4px 10px;
    border-radius: 6px;
}
QMenuBar::item:selected {
    background: $PANEL_ALT;
}
QMenu {
    background: $PANEL_ALT;
    border: 1px solid $BORDER;
    border-radius: 8px;
    padding: 6px;
}
QMenu::item {
    padding: 6px 20px 6px 14px;
    border-radius: 6px;
    background: transparent;
}
QMenu::item:selected {
    background: $ACCENT_DIM;
    color: $TEXT;
}
QMenu::separator {
    height: 1px;
    background: $BORDER;
    margin: 5px 8px;
}
QStatusBar {
    background: $BG;
    color: $TEXT_MUTED;
    border-top: 1px solid $BORDER_SOFT;
}
QStatusBar::item {
    border: none;
}

/* ---------------- Sekmeler ---------------- */
QTabWidget::pane {
    border: 1px solid $BORDER;
    border-radius: 10px;
    background: $BG_SOFT;
    top: -1px;
}
QTabWidget#mainTabs::pane {
    background: $BG;
    padding: 4px;
}
QTabBar {
    background: transparent;
    qproperty-drawBase: 0;
}
QTabBar::tab {
    background: transparent;
    color: $TEXT_MUTED;
    padding: 8px 13px;
    margin-right: 3px;
    border: 1px solid transparent;
    border-bottom: none;
    border-top-left-radius: 8px;
    border-top-right-radius: 8px;
    font-weight: 600;
}
QTabBar::tab:hover {
    color: $TEXT;
    background: $PANEL_ALT;
}
QTabBar::tab:selected {
    background: $PANEL_ALT;
    color: $TEXT;
    border: 1px solid $BORDER;
    border-bottom: 2px solid $ACCENT;
}
QTabWidget#subTabs::pane {
    border: 1px solid $BORDER;
    border-radius: 8px;
    background: $PANEL;
    top: 0px;
    margin-top: -1px;
}
QTabWidget#subTabs QTabBar::tab {
    padding: 6px 12px;
    font-weight: 500;
    font-size: 12px;
}
QTabWidget#subTabs QTabBar::tab:selected {
    border-bottom: 2px solid $ACCENT;
}

/* ---------------- Grup kutuları (kart) ---------------- */
QGroupBox {
    background: $PANEL;
    border: 1px solid $BORDER;
    border-radius: 10px;
    margin-top: 17px;
    padding: 14px 12px 10px 12px;
    font-weight: 600;
}
QGroupBox::title {
    subcontrol-origin: margin;
    subcontrol-position: top left;
    left: 12px;
    top: 1px;
    padding: 0 6px;
    color: $ACCENT;
    background: transparent;
    font-weight: 700;
}
QGroupBox QGroupBox {
    background: $PANEL_ALT;
    border-color: $BORDER_SOFT;
}

/* ---------------- Butonlar ---------------- */
QPushButton {
    background: $PANEL_ALT;
    border: 1px solid $BORDER;
    border-radius: 7px;
    padding: 6px 13px;
    color: $TEXT;
    font-weight: 500;
    min-height: 19px;
}
QPushButton:hover {
    background: $BTN_HOVER;
    border-color: $BTN_BORDER_HOVER;
}
QPushButton:pressed {
    background: $BTN_PRESSED;
}
QPushButton:focus {
    border-color: $ACCENT;
}
QPushButton:disabled {
    color: $TEXT_DIM;
    background: $BTN_DISABLED_BG;
    border-color: $BORDER_SOFT;
}
QPushButton[accent="true"] {
    background: $ACCENT;
    border: 1px solid $ACCENT;
    color: #081420;
    font-weight: 700;
}
QPushButton[accent="true"]:hover {
    background: $ACCENT_HOVER;
    border-color: $ACCENT_HOVER;
}
QPushButton[accent="true"]:pressed {
    background: $ACCENT_DEEP;
}
QPushButton[accent="true"]:disabled {
    background: $ACCENT_DISABLED;
    border-color: $ACCENT_DISABLED;
    color: $TEXT_DIM;
}
QPushButton[danger="true"] {
    background: transparent;
    border: 1px solid $DANGER;
    color: $DANGER;
    font-weight: 600;
}
QPushButton[danger="true"]:hover {
    background: $DANGER_DIM;
}
QPushButton[danger="true"]:disabled {
    background: transparent;
    border-color: $DANGER_DISABLED;
    color: $DANGER_DISABLED;
}
QPushButton[quiet="true"] {
    background: transparent;
    border-color: $BORDER_SOFT;
    color: $TEXT_SOFT;
}
QPushButton[quiet="true"]:hover {
    background: $PANEL_ALT;
    color: $TEXT;
}
QToolButton {
    background: transparent;
    border: 1px solid transparent;
    border-radius: 6px;
    padding: 4px;
}
QToolButton:hover {
    background: $PANEL_ALT;
    border-color: $BORDER;
}

/* ---------------- Girişler ---------------- */
QLineEdit, QComboBox, QSpinBox, QDoubleSpinBox, QTextEdit, QPlainTextEdit {
    background: $INPUT_BG;
    border: 1px solid $BORDER;
    border-radius: 7px;
    padding: 6px 8px;
    color: $TEXT;
    selection-background-color: $ACCENT;
    selection-color: #081420;
}
QLineEdit:hover, QComboBox:hover, QSpinBox:hover, QTextEdit:hover, QPlainTextEdit:hover {
    border-color: $BTN_BORDER_HOVER;
}
QLineEdit:focus, QComboBox:focus, QSpinBox:focus, QDoubleSpinBox:focus,
QTextEdit:focus, QPlainTextEdit:focus {
    border: 1px solid $ACCENT;
}
QLineEdit:read-only {
    background: $PANEL;
    color: $TEXT_SOFT;
}
QLineEdit:disabled, QComboBox:disabled, QSpinBox:disabled {
    color: $TEXT_DIM;
    background: $BTN_DISABLED_BG;
}
QComboBox {
    padding-right: 26px;
}
QComboBox::drop-down {
    subcontrol-origin: padding;
    subcontrol-position: center right;
    border: none;
    width: 26px;
    background: transparent;
}
QComboBox::down-arrow {
    image: $ICON_CHEVRON_DOWN;
    width: 11px;
    height: 11px;
}
QComboBox QAbstractItemView {
    background: $PANEL_ALT;
    border: 1px solid $BORDER;
    border-radius: 8px;
    padding: 4px;
    outline: 0;
    selection-background-color: $ACCENT_DIM;
    selection-color: $TEXT;
}
QSpinBox, QDoubleSpinBox {
    padding-right: 24px;
}
QSpinBox::up-button, QSpinBox::down-button,
QDoubleSpinBox::up-button, QDoubleSpinBox::down-button {
    subcontrol-origin: border;
    width: 20px;
    border: none;
    background: transparent;
}
QSpinBox::up-button, QDoubleSpinBox::up-button {
    subcontrol-position: top right;
    margin-top: 2px;
}
QSpinBox::down-button, QDoubleSpinBox::down-button {
    subcontrol-position: bottom right;
    margin-bottom: 2px;
}
QSpinBox::up-arrow, QDoubleSpinBox::up-arrow {
    image: $ICON_CHEVRON_UP;
    width: 9px;
    height: 9px;
}
QSpinBox::down-arrow, QDoubleSpinBox::down-arrow {
    image: $ICON_CHEVRON_DOWN;
    width: 9px;
    height: 9px;
}
QCheckBox, QRadioButton {
    spacing: 8px;
    background: transparent;
}
QCheckBox::indicator, QRadioButton::indicator {
    width: 16px;
    height: 16px;
    background: $INPUT_BG;
    border: 1px solid $BORDER;
}
QCheckBox::indicator {
    border-radius: 4px;
}
QRadioButton::indicator {
    border-radius: 9px;
}
QCheckBox::indicator:hover, QRadioButton::indicator:hover {
    border-color: $ACCENT;
}
QCheckBox::indicator:checked {
    background: $ACCENT;
    border-color: $ACCENT;
    image: $ICON_CHECK;
}
QRadioButton::indicator:checked {
    background: $ACCENT;
    border: 4px solid $INPUT_BG;
}
QCheckBox::indicator:disabled, QRadioButton::indicator:disabled {
    background: $BTN_DISABLED_BG;
    border-color: $BORDER_SOFT;
}
QCheckBox::indicator:checked:disabled, QRadioButton::indicator:checked:disabled {
    background: $ACCENT_DISABLED;
    border-color: $ACCENT_DISABLED;
}
QCheckBox:disabled, QRadioButton:disabled {
    color: $TEXT_DIM;
}

/* ---------------- Tablolar / listeler ---------------- */
QTableWidget, QTableView {
    background: $PANEL;
    alternate-background-color: $PANEL_ALT;
    border: 1px solid $BORDER;
    border-radius: 8px;
    gridline-color: $BORDER_SOFT;
    outline: 0;
    selection-background-color: $ACCENT_DIM;
    selection-color: $TEXT;
}
QTableWidget::item, QTableView::item {
    padding: 5px 6px;
}
QHeaderView {
    background: transparent;
}
QHeaderView::section {
    background: $PANEL_ALT;
    color: $TEXT_MUTED;
    padding: 6px 8px;
    border: none;
    border-bottom: 1px solid $BORDER;
    font-weight: 700;
    font-size: 12px;
}
QTableCornerButton::section {
    background: $PANEL_ALT;
    border: none;
}
QListWidget {
    background: $PANEL;
    border: 1px solid $BORDER;
    border-radius: 10px;
    outline: 0;
    padding: 4px;
}
QListWidget::item {
    border: 1px solid transparent;
    border-radius: 8px;
    margin: 2px;
    padding: 0px;
}
QListWidget::item:hover {
    background: $PANEL_ALT;
}
QListWidget::item:selected {
    background: $ACCENT_DIM;
    border: 1px solid $ACCENT_BORDER;
    color: $TEXT;
}
QTreeWidget {
    background: $PANEL;
    alternate-background-color: $PANEL_ALT;
    border: 1px solid $BORDER;
    border-radius: 10px;
    outline: 0;
}

/* ---------------- Kaydırma çubukları ---------------- */
QScrollArea {
    border: none;
    background: transparent;
}
QScrollArea > QWidget > QWidget {
    background: transparent;
}
QScrollBar:vertical {
    background: transparent;
    width: 10px;
    margin: 2px 1px 2px 1px;
}
QScrollBar::handle:vertical {
    background: $SCROLL_HANDLE;
    border-radius: 4px;
    min-height: 30px;
}
QScrollBar::handle:vertical:hover {
    background: $SCROLL_HANDLE_HOVER;
}
QScrollBar:horizontal {
    background: transparent;
    height: 10px;
    margin: 1px 2px 1px 2px;
}
QScrollBar::handle:horizontal {
    background: $SCROLL_HANDLE;
    border-radius: 4px;
    min-width: 30px;
}
QScrollBar::handle:horizontal:hover {
    background: $SCROLL_HANDLE_HOVER;
}
QScrollBar::add-line, QScrollBar::sub-line {
    width: 0px;
    height: 0px;
    background: transparent;
}
QScrollBar::add-page, QScrollBar::sub-page {
    background: transparent;
}

/* ---------------- İlerleme çubukları ---------------- */
QProgressBar {
    background: $INPUT_BG;
    border: 1px solid $BORDER;
    border-radius: 6px;
    text-align: center;
    color: $TEXT;
    font-weight: 700;
    font-size: 11px;
    min-height: 15px;
}
QProgressBar::chunk {
    background: $ACCENT;
    border-radius: 5px;
}
QProgressBar[tone="cpu"]::chunk { background: $ACCENT; }
QProgressBar[tone="ram"]::chunk { background: $VIOLET; }
QProgressBar[tone="gpu"]::chunk { background: $SUCCESS; }
QProgressBar[tone="disk"]::chunk { background: $WARN; }
QProgressBar[tone="good"]::chunk { background: $SUCCESS; }
QProgressBar[tone="warn"]::chunk { background: $WARN; }
QProgressBar[tone="bad"]::chunk { background: $DANGER; }

QSplitter::handle {
    background: transparent;
}
QSplitter::handle:horizontal {
    width: 8px;
}
QFrame[hline="true"] {
    background: $BORDER_SOFT;
    max-height: 1px;
    min-height: 1px;
    border: none;
}
"""
)

_ASSETS_DIR = Path(__file__).resolve().parent.parent / "assets"


def _asset_url(name: str) -> str:
    path = _ASSETS_DIR / name
    # Qt QSS: yol ASCII dışı karakter (ör. "Masaüstü") içeriyorsa tırnaksız url() ayrıştırılamaz.
    return f'url("{path.as_posix()}")' if path.is_file() else 'url("")'


_TEMPLATE_VARS = {
    "ICON_CHEVRON_DOWN": _asset_url("chevron-down.svg"),
    "ICON_CHEVRON_UP": _asset_url("chevron-up.svg"),
    "ICON_CHECK": _asset_url("check.svg"),
    "BG": BG,
    "BG_SOFT": BG_SOFT,
    "PANEL": PANEL,
    "PANEL_ALT": PANEL_ALT,
    "INPUT_BG": INPUT_BG,
    "BORDER": BORDER,
    "BORDER_SOFT": BORDER_SOFT,
    "TEXT": TEXT,
    "TEXT_SOFT": TEXT_SOFT,
    "TEXT_MUTED": TEXT_MUTED,
    "TEXT_DIM": TEXT_DIM,
    "ACCENT": ACCENT,
    "ACCENT_HOVER": ACCENT_HOVER,
    "ACCENT_DEEP": ACCENT_DEEP,
    "ACCENT_DIM": mix(ACCENT, PANEL, 0.20),
    "ACCENT_BORDER": mix(ACCENT, PANEL, 0.55),
    "ACCENT_DISABLED": ACCENT_DISABLED,
    "SUCCESS": SUCCESS,
    "WARN": WARN,
    "DANGER": DANGER,
    "DANGER_DIM": mix(DANGER, BG, 0.85),
    "DANGER_DISABLED": DANGER_DISABLED,
    "VIOLET": VIOLET,
    "INFO": INFO,
    "BTN_HOVER": mix(PANEL_ALT, "#ffffff", 0.07),
    "BTN_PRESSED": mix(PANEL_ALT, BG, 0.35),
    "BTN_BORDER_HOVER": mix(BORDER, "#ffffff", 0.14),
    "BTN_DISABLED_BG": mix(PANEL, BG, 0.45),
    "SCROLL_HANDLE": mix(BORDER, "#ffffff", 0.12),
    "SCROLL_HANDLE_HOVER": mix(BORDER, "#ffffff", 0.28),
}


def build_stylesheet() -> str:
    return _QSS.substitute(_TEMPLATE_VARS)


# ---------------------------------------------------------------------------
# Palet + uygulama
# ---------------------------------------------------------------------------

def _build_palette() -> QPalette:
    p = QPalette()
    p.setColor(QPalette.Window, QColor(BG))
    p.setColor(QPalette.WindowText, QColor(TEXT))
    p.setColor(QPalette.Base, QColor(INPUT_BG))
    p.setColor(QPalette.AlternateBase, QColor(PANEL_ALT))
    p.setColor(QPalette.ToolTipBase, QColor(PANEL_ALT))
    p.setColor(QPalette.ToolTipText, QColor(TEXT))
    p.setColor(QPalette.Text, QColor(TEXT))
    p.setColor(QPalette.Button, QColor(PANEL_ALT))
    p.setColor(QPalette.ButtonText, QColor(TEXT))
    p.setColor(QPalette.BrightText, QColor("#ffffff"))
    p.setColor(QPalette.Link, QColor(ACCENT))
    p.setColor(QPalette.LinkVisited, QColor(VIOLET))
    p.setColor(QPalette.Highlight, QColor(ACCENT))
    p.setColor(QPalette.HighlightedText, QColor("#081420"))
    p.setColor(QPalette.PlaceholderText, QColor(TEXT_DIM))
    p.setColor(QPalette.Light, QColor("#3a445c"))
    p.setColor(QPalette.Midlight, QColor(PANEL_ALT))
    p.setColor(QPalette.Mid, QColor(BORDER))
    p.setColor(QPalette.Dark, QColor("#0b0d12"))
    p.setColor(QPalette.Shadow, QColor("#000000"))
    for role in (QPalette.WindowText, QPalette.Text, QPalette.ButtonText):
        p.setColor(QPalette.Disabled, role, QColor(TEXT_DIM))
    p.setColor(QPalette.Disabled, QPalette.Highlight, QColor(ACCENT_DISABLED))
    p.setColor(QPalette.Disabled, QPalette.HighlightedText, QColor(TEXT_DIM))
    return p


def apply_theme(app: QApplication | None = None) -> None:
    """Koyu temayı uygular (idempotent — birden fazla çağrıda yeniden kurmaz)."""
    app = app or QApplication.instance()
    if app is None:
        return
    if app.property(_THEME_PROP):
        return
    with contextlib.suppress(Exception):
        app.setStyle("Fusion")
    app.setPalette(_build_palette())
    app.setStyleSheet(build_stylesheet())
    app.setProperty(_THEME_PROP, True)


# ---------------------------------------------------------------------------
# Widget yardımcıları
# ---------------------------------------------------------------------------

def repolish(widget: QWidget) -> None:
    """Dinamik property değişiminden sonra stili yeniden uygular."""
    style = widget.style()
    style.unpolish(widget)
    style.polish(widget)
    widget.update()


def set_prop(widget: QWidget, name: str, value) -> None:
    widget.setProperty(name, value)
    repolish(widget)


def make_card(widget: QWidget) -> QWidget:
    """widget'a kart görünümü (yuvarlatılmış panel) verir."""
    widget.setProperty("card", True)
    widget.setAttribute(Qt.WA_StyledBackground, True)
    return widget


def accent_button(btn: QPushButton) -> QPushButton:
    btn.setProperty("accent", True)
    return btn


def danger_button(btn: QPushButton) -> QPushButton:
    btn.setProperty("danger", True)
    return btn


def quiet_button(btn: QPushButton) -> QPushButton:
    btn.setProperty("quiet", True)
    return btn


def chip_label(text: str) -> QLabel:  # noqa: F821
    from PySide6.QtWidgets import QLabel

    lbl = QLabel(text)
    lbl.setProperty("chip", True)
    return lbl


def pill_label(text: str, fg: str, bg: str, border: str | None = None) -> QLabel:  # noqa: F821
    """Renkli küçük rozet (rozet/durum etiketi)."""
    from PySide6.QtWidgets import QLabel

    lbl = QLabel(text)
    lbl.setProperty("pill", True)
    lbl.setStyleSheet(
        f"background: {bg}; color: {fg}; border: 1px solid {border or bg};"
        "border-radius: 9px; padding: 2px 9px; font-size: 11px; font-weight: 700;"
    )
    return lbl


# ---------------------------------------------------------------------------
# İkonlar
# ---------------------------------------------------------------------------

def _asset_candidates() -> list[Path]:
    here = Path(__file__).resolve()
    return [
        here.parent.parent / "assets" / "abrek-optimizer.svg",
        here.parents[2] / "assets" / "abrek-optimizer.svg",
    ]


def app_icon() -> QIcon:
    """Uygulama ikonu: paket içi SVG → kök assets → tema."""
    for p in _asset_candidates():
        if p.is_file():
            ic = QIcon(str(p))
            if not ic.isNull():
                return ic
    return QIcon.fromTheme("abrek-optimizer")


def dot_icon(color: str, size: int = 14) -> QIcon:
    """Renkli yuvarlak nokta ikonu (oyun listesi vurguları için)."""
    pm = QPixmap(size, size)
    pm.fill(Qt.transparent)
    p = QPainter(pm)
    p.setRenderHint(QPainter.Antialiasing)
    p.setPen(Qt.NoPen)
    p.setBrush(QColor(color))
    p.drawEllipse(QRectF(1.5, 1.5, size - 3, size - 3))
    p.end()
    return QIcon(pm)


def tab_icon(theme_name: str, color: str = ACCENT, size: int = 16) -> QIcon:
    """Sekme ikonu: sistem temasından bulunursa onu, yoksa renkli rozet çizer."""
    ic = QIcon.fromTheme(theme_name)
    if not ic.isNull():
        return ic

    pm = QPixmap(size, size)
    pm.fill(Qt.transparent)
    painter = QPainter(pm)
    painter.setRenderHint(QPainter.Antialiasing)
    rect = QRectF(1, 1, size - 2, size - 2)
    painter.setPen(Qt.NoPen)
    painter.setBrush(QColor(mix(color, BG, 0.25)))
    painter.drawRoundedRect(rect, 4.5, 4.5)
    painter.setBrush(QColor("#ffffff"))
    inner = QRectF(size * 0.32, size * 0.32, size * 0.36, size * 0.36)
    painter.drawEllipse(inner)
    painter.setBrush(QColor(QColor(color).lighter(115)))
    painter.drawEllipse(QRectF(size * 0.2, size * 0.2, size * 0.22, size * 0.22))
    painter.setPen(QPen(QColor(255, 255, 255, 40), 1))
    painter.setBrush(Qt.NoBrush)
    painter.drawRoundedRect(rect, 4.5, 4.5)
    painter.end()
    return QIcon(pm)
