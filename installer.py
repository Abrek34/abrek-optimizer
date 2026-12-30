#!/usr/bin/env python3
"""Abrek Optimizer grafiksel kurulum, güncelleme ve kaldırma penceresi.

Kullanım:
    ./install-gui.sh              # önerilen: eksikleri otomatik kurar, GUI'yi açar
    .venv/bin/python installer.py # PySide6 kurulu ortamda doğrudan

Pencere; sistem paketlerini (sudo şifresi isteyerek), Qt kütüphanelerini ve
isteğe bağlı oyun araçlarını kurar; ardından install.sh ile .venv, pip paketleri,
~/.local/bin/abrek-optimizer komutu, masaüstü menü girdisi ve ikonu oluşturur.
"""
from __future__ import annotations

import codecs
import os
import shutil
import subprocess
import sys
from collections.abc import Callable
from dataclasses import dataclass, field
from functools import partial
from pathlib import Path

from PySide6.QtCore import QProcess, QProcessEnvironment, Qt, QTimer, Signal
from PySide6.QtGui import QCloseEvent, QFont, QTextCursor
from PySide6.QtWidgets import (
    QApplication,
    QCheckBox,
    QDialog,
    QFrame,
    QHBoxLayout,
    QLabel,
    QLineEdit,
    QMessageBox,
    QPlainTextEdit,
    QProgressBar,
    QPushButton,
    QVBoxLayout,
    QWidget,
)

try:
    from abrekoptimizer import __app_name__, __version__
    from abrekoptimizer.ui import theme
except Exception:  # pragma: no cover - yalnız proje dışında çalıştırılırsa
    __app_name__, __version__, theme = "Abrek Optimizer", "", None

INSTALL_SCRIPT = Path(__file__).resolve().parent / "install.sh"
HELPER_SOURCE = Path(__file__).resolve().parent / "abrekoptimizer" / "privhelper.py"
HELPER_PATH = Path("/usr/local/lib/abrek-optimizer/privhelper.py")
LEGACY_SUDOERS_FILE = Path("/etc/sudoers.d/90-abrek-optimizer")


# ---------------------------------------------------------------------------
# Yol ve ortam yardımcıları
# ---------------------------------------------------------------------------

def _home() -> Path:
    return Path.home()


def wrapper_path() -> Path:
    return _home() / ".local" / "bin" / "abrek-optimizer"


def desktop_path() -> Path:
    return _home() / ".local" / "share" / "applications" / "AbrekOptimizer.desktop"


def icon_path() -> Path:
    return _home() / ".local" / "share" / "icons" / "hicolor" / "scalable" / "apps" / "abrek-optimizer.svg"


def venv_python() -> Path:
    return Path(__file__).resolve().parent / ".venv" / "bin" / "python"


def state_dir() -> Path:
    return Path(os.environ.get("XDG_STATE_HOME") or (_home() / ".local" / "state")) / "abrek-optimizer"


def _c(name: str, fallback: str) -> str:
    """Tema sabitini döner (tema içe aktarılamadıysa yedek renk)."""
    return getattr(theme, name, fallback) if theme is not None else fallback


@dataclass
class EnvInfo:
    """install.sh --check-missing çıktısının ayrıştırılmış hâli."""

    pm: str = ""
    distro: str = ""
    python_ok: bool = True
    venv_ok: bool = True
    helper_ok: bool = False
    missing: dict[str, list[str]] = field(default_factory=lambda: {"core": [], "qt": [], "gaming": []})
    loaded: bool = False
    error: str = ""


def parse_check_output(text: str) -> EnvInfo:
    """`install.sh --check-missing` çıktısını EnvInfo'ya dönüştürür."""
    env = EnvInfo(loaded=True)
    for raw in text.splitlines():
        line = raw.strip()
        if not line:
            continue
        parts = line.split()
        key = parts[0]
        if key == "pm":
            env.pm = parts[1] if len(parts) > 1 else ""
        elif key == "distro":
            env.distro = line.split(" ", 1)[1].strip() if " " in line else ""
        elif key == "python" and len(parts) > 1:
            env.python_ok = parts[1] == "1"
        elif key == "venv" and len(parts) > 1:
            env.venv_ok = parts[1] == "1"
        elif key == "helper" and len(parts) > 1:
            env.helper_ok = parts[1] == "1"
        elif key == "missing" and len(parts) >= 3 and parts[1] in env.missing:
            env.missing[parts[1]].append(parts[2])
    return env


def missing_for_selection(env: EnvInfo, gaming: bool) -> list[str]:
    """Seçili seçeneklere göre eksik sistem paketlerini döner."""
    result: list[str] = []
    if not env.python_ok:
        result.append("python3")
    if not env.venv_ok:
        result.append("python3-venv (ensurepip)")
    for group in ("core", "qt"):
        for pkg in env.missing.get(group, []):
            if pkg not in result:
                result.append(pkg)
    if gaming:
        for pkg in env.missing.get("gaming", []):
            if pkg not in result:
                result.append(pkg)
    return result


def helper_trusted(path: Path | None = None) -> bool:
    """Yardımcı root sahipli, çalıştırılabilir, sembol değil ve grup/dünya yazmasız mı?

    Üst klasörlerin de root sahipli ve grup/dünya yazılamaz olması gerekir
    (bağlantı/ikame saldırılarını engeller).
    """
    import stat

    p = path or HELPER_PATH
    try:
        st = os.lstat(p)
    except OSError:
        return False
    if not stat.S_ISREG(st.st_mode) or not (st.st_mode & 0o111):
        return False
    if st.st_uid != 0 or (st.st_mode & 0o022):
        return False
    for d in (p.parent, *p.parent.parents):
        try:
            dst = os.lstat(d)
        except OSError:
            return False
        if not stat.S_ISDIR(dst.st_mode) or dst.st_uid != 0 or (dst.st_mode & 0o022):
            return False
    return True


def system_phase_needed(env: EnvInfo, gaming: bool, helper: bool = True) -> bool:
    """Sistem (sudo) aşamasına gerek var mı? (paketler, venv veya yardımcı)"""
    if not env.loaded or env.error:
        return True
    if helper and not env.helper_ok:
        return True
    if not env.pm:
        return False
    return bool(missing_for_selection(env, gaming)) or not env.python_ok or not env.venv_ok


def build_system_args(gaming: bool, helper: bool = True) -> list[str]:
    args = ["--system-only", "--yes"]
    if gaming:
        args.append("--gaming-tools")
    if not helper:
        args.append("--skip-helper")
    return args


def sudo_available() -> bool:
    return shutil.which("sudo") is not None


def sudo_nopasswd_ok() -> bool:
    """sudo şifresi sormadan (root veya NOPASSWD/cached) çalışıyor mu?"""
    if os.geteuid() == 0:
        return True
    try:
        proc = subprocess.run(["sudo", "-n", "true"], capture_output=True, timeout=5, check=False)
    except (OSError, subprocess.TimeoutExpired):
        return False
    return proc.returncode == 0


def validate_sudo_password(password: str) -> tuple[bool, str]:
    """sudo şifresini doğrular; (başarılı, hata_mesajı) döner."""
    try:
        proc = subprocess.run(
            ["sudo", "-S", "-p", "", "-v"],
            input=password + "\n",
            text=True,
            capture_output=True,
            timeout=15,
            check=False,
        )
    except (OSError, subprocess.TimeoutExpired) as exc:
        return False, str(exc)
    detail = (proc.stderr or proc.stdout or "").strip()
    return proc.returncode == 0, detail


def verify_install() -> tuple[bool, str]:
    """Kullanıcı kurulumunu doğrular (komut, menü girdisi, ikon, .venv)."""
    problems: list[str] = []
    wrapper = wrapper_path()
    if not (wrapper.exists() and os.access(wrapper, os.X_OK)):
        problems.append("abrek-optimizer komutu bulunamadı")
    if not desktop_path().exists():
        problems.append("masaüstü menü girdisi bulunamadı")
    if not icon_path().exists():
        problems.append("uygulama ikonu bulunamadı")
    py = venv_python()
    if not py.exists():
        problems.append(".venv/bin/python bulunamadı")
    else:
        try:
            proc = subprocess.run(
                [str(py), "-c", "import PySide6, psutil; import abrekoptimizer"],
                capture_output=True,
                text=True,
                timeout=20,
                cwd=str(Path(__file__).resolve().parent),
                check=False,
            )
            if proc.returncode != 0:
                detail = (proc.stderr or proc.stdout or "").strip().splitlines()
                problems.append("Python bağımlılıkları eksik" + (f" ({detail[-1]})" if detail else ""))
        except (OSError, subprocess.TimeoutExpired):
            problems.append("doğrulama komutu çalıştırılamadı")
    if problems:
        return False, "Doğrulama sorunları: " + "; ".join(problems)
    return True, "Tüm bileşenler yerinde."


def verify_uninstall() -> tuple[bool, str]:
    """Kaldırma sonrası geriye kullanıcı dosyası kalmadığını doğrular."""
    leftovers: list[str] = []
    for label, path in (
        ("komut", wrapper_path()),
        ("menü girdisi", desktop_path()),
        ("ikon", icon_path()),
        (".venv", Path(__file__).resolve().parent / ".venv"),
    ):
        if path.exists():
            leftovers.append(label)
    if leftovers:
        return False, "Kaldırılamayan bileşenler: " + ", ".join(leftovers)
    return True, "Kullanıcı dosyaları temiz."


# ---------------------------------------------------------------------------
# Küçük bileşenler
# ---------------------------------------------------------------------------

class StepRow(QWidget):
    """Kurulum adımı satırı: durum noktası + başlık + durum etiketi."""

    def __init__(self, title: str, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        lay = QHBoxLayout(self)
        lay.setContentsMargins(2, 2, 2, 2)
        lay.setSpacing(8)
        self.dot = QLabel("○")
        self.dot.setFixedWidth(16)
        self.title_lbl = QLabel(title)
        self.state_lbl = QLabel("Bekliyor")
        self.state_lbl.setAlignment(Qt.AlignmentFlag.AlignRight | Qt.AlignmentFlag.AlignVCenter)
        lay.addWidget(self.dot)
        lay.addWidget(self.title_lbl, 1)
        lay.addWidget(self.state_lbl)
        self.set_state("pending")

    def set_title(self, title: str) -> None:
        self.title_lbl.setText(title)

    def set_state(self, state: str, text: str | None = None) -> None:
        colors = {
            "pending": _c("TEXT_DIM", "#5f6b82"),
            "running": _c("ACCENT", "#3daee9"),
            "ok": _c("SUCCESS", "#34d399"),
            "skip": _c("TEXT_MUTED", "#8f9bb3"),
            "error": _c("DANGER", "#f87171"),
        }
        marks = {"pending": "○", "running": "◐", "ok": "●", "skip": "○", "error": "●"}
        labels = {
            "pending": "Bekliyor",
            "running": "Çalışıyor…",
            "ok": "Tamamlandı",
            "skip": "Atlandı",
            "error": "Hata",
        }
        color = colors.get(state, colors["pending"])
        self.dot.setText(marks.get(state, "○"))
        self.dot.setStyleSheet(f"color: {color}; font-size: 15px; background: transparent;")
        title_color = _c("TEXT", "#e8ecf5") if state in ("pending", "running", "ok") else color
        self.title_lbl.setStyleSheet(f"font-weight: 600; color: {title_color}; background: transparent;")
        self.state_lbl.setText(text if text is not None else labels.get(state, ""))
        self.state_lbl.setStyleSheet(
            f"color: {color}; font-weight: 700; font-size: 11px; background: transparent;"
        )


class SudoDialog(QDialog):
    """Sudo şifresi sormak için küçük, modal dialog."""

    def __init__(self, parent: QWidget | None = None, *, message: str = "", error: str = "") -> None:
        super().__init__(parent)
        self.setWindowTitle("Yönetici izni (sudo)")
        self.setModal(True)
        self.setMinimumWidth(500)
        self._password = ""

        lay = QVBoxLayout(self)
        lay.setContentsMargins(22, 18, 22, 16)
        lay.setSpacing(10)

        title = QLabel("sudo şifresi gerekli")
        title.setProperty("role", "h2")
        lay.addWidget(title)

        info = QLabel(message or "Sistem paketlerini kurmak için yönetici (sudo) izni gerekiyor.")
        info.setWordWrap(True)
        lay.addWidget(info)

        self.edit = QLineEdit()
        self.edit.setEchoMode(QLineEdit.EchoMode.Password)
        self.edit.setPlaceholderText("sudo şifresi")
        self.edit.returnPressed.connect(self._accept)
        lay.addWidget(self.edit)

        self.show_chk = QCheckBox("Şifreyi göster")
        self.show_chk.toggled.connect(self._toggle_echo)
        lay.addWidget(self.show_chk)

        self.error_lbl = QLabel(error)
        self.error_lbl.setWordWrap(True)
        self.error_lbl.setStyleSheet(f"color: {_c('DANGER', '#f87171')}; background: transparent;")
        self.error_lbl.setVisible(bool(error))
        lay.addWidget(self.error_lbl)

        row = QHBoxLayout()
        row.addStretch(1)
        cancel_btn = QPushButton("Vazgeç")
        cancel_btn.clicked.connect(self.reject)
        row.addWidget(cancel_btn)
        ok_btn = QPushButton("Devam")
        ok_btn.setDefault(True)
        if theme is not None:
            theme.accent_button(ok_btn)
        ok_btn.clicked.connect(self._accept)
        row.addWidget(ok_btn)
        lay.addLayout(row)

    def _toggle_echo(self, show: bool) -> None:
        self.edit.setEchoMode(QLineEdit.EchoMode.Normal if show else QLineEdit.EchoMode.Password)

    def _accept(self) -> None:
        if not self.edit.text():
            self.edit.setFocus()
            return
        self._password = self.edit.text()
        self.accept()

    @property
    def password(self) -> str:
        return self._password


# ---------------------------------------------------------------------------
# Ana pencere
# ---------------------------------------------------------------------------

class InstallerWindow(QWidget):
    """Kurulum / güncelleme / kaldırma sihirbazı."""

    env_loaded = Signal(object)

    def __init__(self) -> None:
        super().__init__()
        self.setWindowTitle(f"{__app_name__} — Kurulum")
        self.resize(920, 700)
        self.setMinimumSize(760, 580)
        if theme is not None:
            self.setWindowIcon(theme.app_icon())

        self.env = EnvInfo(loaded=False)
        self._env_proc: QProcess | None = None
        self._proc: QProcess | None = None
        self._decoder: codecs.IncrementalDecoder | None = None
        self._busy = False
        self._op = ""
        self._actions: list[Callable[[], None]] = []
        self._action_idx = 0
        self._current_step: StepRow | None = None
        self._completed_steps = 0
        self._sudo_password = ""
        self._log_file: Path | None = None

        self._build_ui()
        self._update_action_buttons()
        QTimer.singleShot(80, self.refresh_env)

    # ------------------------------------------------------------------ arayüz
    def _build_ui(self) -> None:
        root = QVBoxLayout(self)
        root.setContentsMargins(16, 14, 16, 14)
        root.setSpacing(12)

        # Başlık
        header = QHBoxLayout()
        header.setSpacing(12)
        icon_lbl = QLabel()
        icon_lbl.setFixedSize(46, 46)
        icon_lbl.setStyleSheet("background: transparent;")
        if theme is not None:
            icon = theme.app_icon()
            if not icon.isNull():
                icon_lbl.setPixmap(icon.pixmap(44, 44))
        header.addWidget(icon_lbl)
        title_col = QVBoxLayout()
        title_col.setSpacing(1)
        title = QLabel(f"{__app_name__} Kurulumu")
        title.setProperty("role", "h1")
        ver = f" · v{__version__}" if __version__ else ""
        subtitle = QLabel(f"Sistem ve Oyun Performansı{ver} — kurulum, güncelleme ve kaldırma")
        subtitle.setProperty("role", "caption")
        title_col.addWidget(title)
        title_col.addWidget(subtitle)
        header.addLayout(title_col)
        header.addStretch(1)
        self.env_chip = QLabel("Ortam denetleniyor…")
        if theme is not None:
            theme.set_prop(self.env_chip, "chip", True)
        header.addWidget(self.env_chip, 0, Qt.AlignmentFlag.AlignVCenter)
        root.addLayout(header)

        # Seçenekler kartı
        opt_card = QFrame()
        if theme is not None:
            theme.make_card(opt_card)
        opt = QVBoxLayout(opt_card)
        opt.setContentsMargins(14, 12, 14, 12)
        opt.setSpacing(6)
        opt_title = QLabel("Kurulum seçenekleri")
        opt_title.setProperty("role", "h2")
        opt.addWidget(opt_title)

        self.sys_chk = QCheckBox("Sistem bağımlılıkları + Qt kütüphaneleri (sudo ile)")
        self.sys_chk.setChecked(True)
        self.sys_chk.setToolTip(
            "Python 3, pip ve PySide6'nın ihtiyaç duyduğu X11/Wayland/Qt sistem kütüphaneleri."
        )
        self.sys_chk.toggled.connect(self._on_options_changed)
        opt.addWidget(self.sys_chk)
        self.sys_info = self._info_label("Denetleniyor…")
        opt.addWidget(self.sys_info)

        self.gaming_chk = QCheckBox(
            "Oyun araçları (gamemode, mangohud, gamescope, scx-scheds, proton-cachyos…)"
        )
        self.gaming_chk.setChecked(True)
        self.gaming_chk.setToolTip(
            "Oyun Modu ve Oyun Profilleri özelliklerinin kullandığı araçlar. Depoda bulunmayanlar atlanır."
        )
        self.gaming_chk.toggled.connect(self._on_options_changed)
        opt.addWidget(self.gaming_chk)
        self.gaming_info = self._info_label("Denetleniyor…")
        opt.addWidget(self.gaming_info)

        self.helper_chk = QCheckBox(
            "Ayrıcalıklı yardımcıyı kur (pkexec ile güvenli root işlemleri)"
        )
        self.helper_chk.setChecked(True)
        self.helper_chk.setToolTip(
            "privhelper.py dosyasını /usr/local/lib/abrek-optimizer/privhelper.py konumuna root sahipli "
            "0755 olarak kurar. Uygulama ayrıcalıklı işlemleri pkexec + bu yardımcı ile yürütür; "
            "NOPASSWD sudoers kuralı yazılmaz."
        )
        self.helper_chk.toggled.connect(self._on_options_changed)
        opt.addWidget(self.helper_chk)
        self.helper_info = self._info_label(
            "Kurulacak: /usr/local/lib/abrek-optimizer/privhelper.py (root sahipli 0755). "
            "NOPASSWD sudoers kuralı yazılmaz; yoksa ayrıcalıklı işlemler terminale düşer."
        )
        opt.addWidget(self.helper_info)

        note = self._info_label(
            "Uygulama kodu proje içindeki .venv'e kurulur; ~/.local/bin/abrek-optimizer komutu, "
            "masaüstü menü girdisi ve ikon eklenir. Var olan eski NOPASSWD sudoers kuralı kurulumda kaldırılır."
        )
        opt.addWidget(note)
        root.addWidget(opt_card)

        # Adımlar kartı
        steps_card = QFrame()
        if theme is not None:
            theme.make_card(steps_card)
        st = QVBoxLayout(steps_card)
        st.setContentsMargins(14, 10, 14, 12)
        st.setSpacing(5)
        self.step_system = StepRow("Sistem paketleri (sudo)")
        self.step_app = StepRow("Uygulama kurulumu (.venv, pip, menü girdisi)")
        self.step_verify = StepRow("Doğrulama")
        for row in (self.step_system, self.step_app, self.step_verify):
            st.addWidget(row)
        self.progress = QProgressBar()
        self.progress.setRange(0, 3)
        self.progress.setValue(0)
        self.progress.setTextVisible(False)
        self.progress.setFixedHeight(14)
        st.addWidget(self.progress)
        root.addWidget(steps_card)

        # Günlük
        self.log = QPlainTextEdit()
        self.log.setReadOnly(True)
        self.log.setPlaceholderText("Kurulum günlüğü burada görünecek…")
        self.log.setMaximumBlockCount(6000)
        mono = QFont("monospace")
        mono.setStyleHint(QFont.StyleHint.Monospace)
        mono.setPointSize(9)
        self.log.setFont(mono)
        root.addWidget(self.log, 1)

        self.status_lbl = QLabel("Hazır.")
        self.status_lbl.setProperty("role", "caption")
        root.addWidget(self.status_lbl)

        # Düğmeler
        btn_row = QHBoxLayout()
        btn_row.setSpacing(8)
        self.launch_btn = QPushButton("Uygulamayı Başlat")
        self.uninstall_btn = QPushButton("Kaldır")
        self.close_btn = QPushButton("Kapat")
        self.install_btn = QPushButton("Kur / Güncelle")
        self.install_btn.setDefault(True)
        if theme is not None:
            theme.quiet_button(self.launch_btn)
            theme.quiet_button(self.uninstall_btn)
            theme.quiet_button(self.close_btn)
            theme.accent_button(self.install_btn)
        self.uninstall_btn.setStyleSheet(f"color: {_c('DANGER', '#f87171')};")
        self.launch_btn.clicked.connect(self._launch_app)
        self.uninstall_btn.clicked.connect(self._confirm_uninstall)
        self.close_btn.clicked.connect(self.close)
        self.install_btn.clicked.connect(self._start_install)
        btn_row.addWidget(self.launch_btn)
        btn_row.addWidget(self.uninstall_btn)
        btn_row.addStretch(1)
        btn_row.addWidget(self.close_btn)
        btn_row.addWidget(self.install_btn)
        root.addLayout(btn_row)

    @staticmethod
    def _info_label(text: str) -> QLabel:
        lbl = QLabel(text)
        lbl.setProperty("role", "caption")
        lbl.setWordWrap(True)
        lbl.setContentsMargins(24, 0, 0, 2)
        return lbl

    # ------------------------------------------------------------ ortam denetimi
    def refresh_env(self) -> None:
        """`install.sh --check-missing` ile eksik paketleri arka planda denetler."""
        if self._env_proc is not None and self._env_proc.state() != QProcess.ProcessState.NotRunning:
            return
        self.env_chip.setText("Ortam denetleniyor…")
        proc = QProcess(self)
        proc.setWorkingDirectory(str(Path(__file__).resolve().parent))
        proc.setProgram("bash")
        proc.setArguments([str(INSTALL_SCRIPT), "--check-missing"])
        proc.setProcessChannelMode(QProcess.ProcessChannelMode.MergedChannels)
        proc.finished.connect(self._on_env_finished)
        proc.errorOccurred.connect(self._on_env_error)
        self._env_proc = proc
        proc.start()

    def _on_env_finished(self, exit_code: int, _status) -> None:
        proc = self._env_proc
        if proc is None:
            return
        self._env_proc = None
        out = bytes(proc.readAllStandardOutput()).decode("utf-8", "replace")
        proc.deleteLater()
        if exit_code == 0:
            self.env = parse_check_output(out)
        else:
            self.env = EnvInfo(loaded=True, error=f"çıkış kodu {exit_code}")
        self._apply_env_to_ui()

    def _on_env_error(self, error) -> None:
        proc = self._env_proc
        if proc is None or error != QProcess.ProcessError.FailedToStart:
            return
        msg = proc.errorString()
        self._env_proc = None
        proc.deleteLater()
        self.env = EnvInfo(loaded=True, error=msg)
        self._apply_env_to_ui()

    def _apply_env_to_ui(self) -> None:
        env = self.env
        pm_ok = bool(env.pm) and not env.error
        if env.error:
            self.env_chip.setText("Ortam bilgisi alınamadı")
            self.sys_info.setText(f"Sistem denetimi yapılamadı ({env.error}).")
            self.gaming_info.setText("Sistem denetimi yapılamadığı için oyun araçları da denetlenemedi.")
        else:
            self.env_chip.setText(f"{env.distro or 'Linux'} · {env.pm or 'paket yöneticisi yok'}")
            if pm_ok:
                core_qt = missing_for_selection(env, gaming=False)
                if core_qt:
                    self.sys_info.setText(
                        "Eksik: " + ", ".join(core_qt) + "  — kurulumda sudo şifresi istenir."
                    )
                elif not env.helper_ok:
                    self.sys_info.setText(
                        "Sistem paketleri kurulu; ayrıcalıklı yardımcı kurulacak (sudo gerekir)."
                    )
                else:
                    self.sys_info.setText("Tüm sistem bağımlılıkları zaten kurulu — bu adım için sudo gerekmez.")
                gaming_missing = env.missing.get("gaming", [])
                if gaming_missing:
                    self.gaming_info.setText(
                        "Eksik: " + ", ".join(gaming_missing) + "  — sistem paketleri adımı açıkken kurulur."
                    )
                else:
                    self.gaming_info.setText("Tüm oyun araçları zaten kurulu.")
            else:
                self.sys_info.setText("Desteklenen paket yöneticisi bulunamadı — sistem paketleri elle kurulmalı.")
                self.gaming_info.setText("Paket yöneticisi olmadığı için oyun araçları otomatik kurulamaz.")
        if env.error:
            self.helper_info.setText("Ortam bilgisi alınamadığı için yardımcı durumu denetlenemedi.")
        elif env.helper_ok:
            self.helper_info.setText(
                f"Yardımcı kurulu ve güvenilir: {HELPER_PATH} (root, 0755)."
            )
        else:
            self.helper_info.setText(
                f"Kurulacak: {HELPER_PATH} (root sahipli 0755). NOPASSWD sudoers yazılmaz."
            )
        if LEGACY_SUDOERS_FILE.exists():
            self.helper_info.setText(
                self.helper_info.text() + " Eski NOPASSWD sudoers kuralı bulundu; kurulumda kaldırılır."
            )
        if not pm_ok:
            self.sys_chk.setChecked(False)
        self.sys_chk.setEnabled(pm_ok and not self._busy)
        self._on_options_changed()
        self._update_action_buttons()
        self.env_loaded.emit(env)

    def _on_options_changed(self, _checked: bool = False) -> None:
        sys_on = self.sys_chk.isChecked() and self.sys_chk.isEnabled() and not self._busy
        for w in (self.gaming_chk, self.gaming_info, self.helper_chk, self.helper_info):
            w.setEnabled(sys_on)

    def _update_action_buttons(self) -> None:
        py = venv_python()
        has_venv = py.exists()
        installed = wrapper_path().exists() or desktop_path().exists()
        self.install_btn.setEnabled(not self._busy and self.env.loaded)
        self.launch_btn.setEnabled(not self._busy and wrapper_path().exists() and has_venv)
        self.uninstall_btn.setEnabled(not self._busy and (installed or has_venv))
        self.close_btn.setEnabled(not self._busy)

    def _set_status(self, text: str) -> None:
        self.status_lbl.setText(text)

    # -------------------------------------------------------------- günlük
    def _append_log(self, text: str) -> None:
        if not text:
            return
        norm = text.replace("\r\n", "\n").replace("\r", "\n")
        self.log.moveCursor(QTextCursor.MoveOperation.End)
        self.log.insertPlainText(norm)
        self.log.moveCursor(QTextCursor.MoveOperation.End)

    def _save_log(self) -> None:
        try:
            d = state_dir()
            d.mkdir(parents=True, exist_ok=True)
            self._log_file = d / "install.log"
            self._log_file.write_text(self.log.toPlainText() + "\n", encoding="utf-8")
        except OSError as exc:
            self._log_file = None
            self._append_log(f"\n[Günlük kaydedilemedi: {exc}]\n")

    # ------------------------------------------------------------ süreç yönetimi
    def _start_phase(
        self,
        step: StepRow,
        program: str,
        args: list[str],
        stdin_text: str | None = None,
    ) -> None:
        self._current_step = step
        step.set_state("running")
        proc = QProcess(self)
        proc.setWorkingDirectory(str(Path(__file__).resolve().parent))
        proc.setProgram(program)
        proc.setArguments(args)
        proc.setProcessChannelMode(QProcess.ProcessChannelMode.MergedChannels)
        qenv = QProcessEnvironment.systemEnvironment()
        qenv.insert("ABREK_INSTALLER", "1")
        proc.setProcessEnvironment(qenv)
        proc.readyReadStandardOutput.connect(self._on_proc_output)
        proc.finished.connect(self._on_proc_finished)
        proc.errorOccurred.connect(self._on_proc_error)
        self._decoder = codecs.getincrementaldecoder("utf-8")("replace")
        self._proc = proc
        proc.start()
        if stdin_text is not None and proc.waitForStarted(3000):
            proc.write(stdin_text.encode("utf-8"))
            proc.closeWriteChannel()

    def _drain_output(self, final: bool) -> None:
        if self._proc is None:
            return
        data = bytes(self._proc.readAllStandardOutput())
        text = data.decode("utf-8", "replace") if self._decoder is None else self._decoder.decode(data, final=final)
        if text:
            self._append_log(text)

    def _on_proc_output(self) -> None:
        self._drain_output(final=False)

    def _on_proc_finished(self, exit_code: int, _status) -> None:
        proc = self._proc
        if proc is None:
            return
        self._drain_output(final=True)
        self._proc = None
        self._decoder = None
        proc.deleteLater()
        if exit_code == 0:
            if self._current_step is not None:
                self._current_step.set_state("ok", "Tamamlandı")
            self._step_done_and_continue()
        else:
            if self._current_step is not None:
                self._current_step.set_state("error", "Hata")
            self._finish_operation(False, f"Komut başarısız oldu (çıkış kodu {exit_code}).")

    def _on_proc_error(self, error) -> None:
        proc = self._proc
        if proc is None or error != QProcess.ProcessError.FailedToStart:
            return
        msg = proc.errorString()
        self._proc = None
        self._decoder = None
        proc.deleteLater()
        if self._current_step is not None:
            self._current_step.set_state("error", "Başlatılamadı")
        self._finish_operation(False, f"Komut başlatılamadı: {msg}")

    # ------------------------------------------------------------ akış yönetimi
    def _run_actions(self, actions: list[Callable[[], None]]) -> None:
        self._actions = list(actions)
        self._action_idx = 0
        self._run_next_action()

    def _run_next_action(self) -> None:
        if not self._busy:
            return
        if self._action_idx >= len(self._actions):
            self._finish_operation(True)
            return
        action = self._actions[self._action_idx]
        self._action_idx += 1
        action()

    def _step_done_and_continue(self) -> None:
        self._completed_steps = min(3, self._completed_steps + 1)
        self.progress.setValue(self._completed_steps)
        self._run_next_action()

    def _skip_step(self, step: StepRow, text: str) -> None:
        step.set_state("skip", text)
        self._step_done_and_continue()

    def _begin_busy(self, op: str) -> None:
        self._busy = True
        self._op = op
        self._actions = []
        self._action_idx = 0
        self._completed_steps = 0
        self._current_step = None
        self.log.clear()
        self.progress.setValue(0)
        for row in (self.step_system, self.step_app, self.step_verify):
            row.set_state("pending")
        if op == "install":
            self.step_system.set_title("Sistem paketleri (sudo)")
            self.step_app.set_title("Uygulama kurulumu (.venv, pip, menü girdisi)")
            self.step_verify.set_title("Doğrulama")
            self.install_btn.setText("Kuruluyor…")
        else:
            self.step_system.set_title("Ayrıcalıklı yardımcıyı kaldır (sudo)")
            self.step_app.set_title("Kullanıcı dosyaları (.venv, komut, menü, ikon)")
            self.step_verify.set_title("Doğrulama")
            self.install_btn.setText("Kaldırılıyor…")
        self._set_busy(True)

    def _set_busy(self, busy: bool) -> None:
        self._busy = busy
        self.sys_chk.setEnabled(not busy and bool(self.env.pm) and not self.env.error)
        self._on_options_changed()
        self._update_action_buttons()

    def _finish_operation(self, ok: bool, message: str = "") -> None:
        if not self._busy:
            return
        op = self._op
        if message:
            self._append_log(f"\n[{__app_name__}] {message}\n")
        self._append_log(f"\n=== {'TAMAMLANDI' if ok else 'BAŞARISIZ'} ===\n")
        self._save_log()
        self._sudo_password = ""
        self._proc = None
        self._set_busy(False)
        self.install_btn.setText("Yeniden Kur / Onar" if ok and op == "install" else "Kur / Güncelle")
        if ok:
            if op == "install":
                self._set_status("Kurulum tamamlandı ✓")
                QMessageBox.information(
                    self,
                    "Kurulum",
                    "Kurulum başarıyla tamamlandı.\n\n'Uygulamayı Başlat' ile hemen açabilirsiniz.",
                )
            else:
                self._set_status("Kaldırma tamamlandı.")
                QMessageBox.information(
                    self,
                    "Kaldır",
                    "Abrek Optimizer kullanıcı kurulumu kaldırıldı.\nProje klasörü ve ayarlarınız korundu.",
                )
        else:
            self._set_status("İşlem tamamlanamadı — ayrıntılar günlükte.")
            hint = f"\n\nGünlük: {self._log_file}" if self._log_file else ""
            QMessageBox.critical(self, "Hata", f"İşlem tamamlanamadı.\n{message}{hint}")
        self._current_step = None
        self.refresh_env()

    # ------------------------------------------------------------ sudo şifresi
    def _ask_sudo_password(self, message: str) -> bool:
        error = ""
        for _attempt in range(3):
            dlg = SudoDialog(self, message=message, error=error)
            try:
                if dlg.exec() != QDialog.DialogCode.Accepted:
                    return False
                password = dlg.password
            finally:
                dlg.deleteLater()
            ok, detail = validate_sudo_password(password)
            if ok:
                self._sudo_password = password
                return True
            self._sudo_password = ""
            error = "Şifre hatalı veya sudo izni reddedildi."
            if detail:
                error += f"\n{detail[:240]}"
        return False

    # ------------------------------------------------------------ kurulum
    def _start_install(self) -> None:
        if self._busy:
            return
        pm_ok = bool(self.env.pm) and not self.env.error
        sys_enabled = self.sys_chk.isChecked() and pm_ok
        gaming = self.gaming_chk.isChecked() and sys_enabled
        helper = self.helper_chk.isChecked() and sys_enabled
        skipped_for_sudo = False

        need_sudo = (
            sys_enabled
            and system_phase_needed(self.env, gaming, helper)
            and os.geteuid() != 0
            and not sudo_nopasswd_ok()
        )
        if need_sudo:
            if not sudo_available():
                ans = QMessageBox.question(
                    self,
                    "sudo bulunamadı",
                    "sudo bulunamadı. Sistem paketleri atlanıp yalnız kullanıcı kurulumu yapılsın mı?",
                    QMessageBox.StandardButton.Yes | QMessageBox.StandardButton.No,
                    QMessageBox.StandardButton.Yes,
                )
                if ans != QMessageBox.StandardButton.Yes:
                    return
                sys_enabled = False
                gaming = False
                helper = False
                skipped_for_sudo = True
            elif not self._ask_sudo_password(
                "Sistem paketleri (sudo ile) kurulacak.\n"
                "Şifreniz yalnızca bu kurulum sırasında bellekte tutulur, kaydedilmez."
            ):
                return

        need_system = sys_enabled and system_phase_needed(self.env, gaming, helper)
        if not need_system:
            if skipped_for_sudo:
                reason = "Atlandı (sudo yok)"
            elif not pm_ok:
                reason = "Atlandı (sistem denetimi yok)" if self.env.error else "Atlandı (paket yöneticisi yok)"
            elif not sys_enabled:
                reason = "Atlandı (seçilmedi)"
            else:
                reason = "Eksik yok"
        else:
            reason = ""

        self._begin_busy("install")
        self._set_status("Kurulum başlıyor…")
        actions: list[Callable[[], None]] = []
        if need_system:
            actions.append(partial(self._begin_system_install, gaming, helper))
        else:
            actions.append(partial(self._skip_step, self.step_system, reason))
        actions.append(self._begin_user_install)
        actions.append(self._begin_verify_install)
        self._run_actions(actions)

    def _begin_system_install(self, gaming: bool, helper: bool) -> None:
        args = build_system_args(gaming, helper)
        script = str(INSTALL_SCRIPT)
        self._set_status("Sistem paketleri kuruluyor (sudo)…")
        if os.geteuid() == 0:
            self._start_phase(self.step_system, "bash", [script, *args])
        elif self._sudo_password:
            self._start_phase(
                self.step_system,
                "sudo",
                ["-S", "-p", "", "bash", script, *args],
                self._sudo_password + "\n",
            )
        else:
            self._start_phase(self.step_system, "sudo", ["-n", "bash", script, *args])

    def _begin_user_install(self) -> None:
        self._set_status("Uygulama kuruluyor (.venv, pip, menü girdisi)…")
        self._start_phase(
            self.step_app,
            "bash",
            [str(INSTALL_SCRIPT), "--yes", "--skip-system"],
        )

    def _begin_verify_install(self) -> None:
        self._current_step = self.step_verify
        self.step_verify.set_state("running")
        self._set_status("Kurulum doğrulanıyor…")
        QTimer.singleShot(0, self._do_verify_install)

    def _do_verify_install(self) -> None:
        if not self._busy:
            return
        ok, detail = verify_install()
        if ok:
            self.step_verify.set_state("ok", "Tamamlandı")
            self._step_done_and_continue()
        else:
            self.step_verify.set_state("error", "Eksik")
            self._finish_operation(False, detail)

    # ------------------------------------------------------------ kaldırma
    def _confirm_uninstall(self) -> None:
        if self._busy:
            return
        ans = QMessageBox.question(
            self,
            "Kaldır",
            "Abrek Optimizer bu kullanıcı için kaldırılsın mı?\n\n"
            "• ~/.local/bin/abrek-optimizer\n"
            "• Masaüstü menü girdisi ve ikon\n"
            "• Proje .venv klasörü\n\n"
            "Proje klasörü ve ayarlarınız silinmez.",
            QMessageBox.StandardButton.Yes | QMessageBox.StandardButton.No,
            QMessageBox.StandardButton.No,
        )
        if ans != QMessageBox.StandardButton.Yes:
            return

        has_root_parts = HELPER_PATH.exists() or LEGACY_SUDOERS_FILE.exists()
        need_root_cleanup = has_root_parts
        skipped_for_sudo = False
        if need_root_cleanup and os.geteuid() != 0 and not sudo_nopasswd_ok():
            if not sudo_available():
                ans = QMessageBox.question(
                    self,
                    "sudo bulunamadı",
                    "Ayrıcalıklı yardımcı (/usr/local/lib/abrek-optimizer/privhelper.py) sudo olmadan silinemez.\n"
                    "Kullanıcı dosyaları yine de kaldırılsın mı?",
                    QMessageBox.StandardButton.Yes | QMessageBox.StandardButton.No,
                    QMessageBox.StandardButton.Yes,
                )
                if ans != QMessageBox.StandardButton.Yes:
                    return
                need_root_cleanup = False
                skipped_for_sudo = True
            elif not self._ask_sudo_password(
                "Ayrıcalıklı yardımcı (/usr/local/lib/abrek-optimizer/privhelper.py) kaldırılacak.\n"
                "Şifreniz yalnızca bu işlem sırasında bellekte tutulur, kaydedilmez."
            ):
                return

        self._begin_busy("uninstall")
        self._set_status("Kaldırma başlıyor…")
        actions: list[Callable[[], None]] = []
        if need_root_cleanup:
            actions.append(self._begin_remove_helper)
        else:
            actions.append(
                partial(self._skip_step, self.step_system, "Atlandı (sudo yok)" if skipped_for_sudo else "Gerek yok")
            )
        actions.append(self._begin_user_uninstall)
        actions.append(self._begin_verify_uninstall)
        self._run_actions(actions)

    def _begin_remove_helper(self) -> None:
        self._set_status("Ayrıcalıklı yardımcı kaldırılıyor…")
        script = str(INSTALL_SCRIPT)
        args = ["--remove-helper", "--yes"]
        if os.geteuid() == 0:
            self._start_phase(self.step_system, "bash", [script, *args])
        elif self._sudo_password:
            self._start_phase(
                self.step_system,
                "sudo",
                ["-S", "-p", "", "bash", script, *args],
                self._sudo_password + "\n",
            )
        else:
            self._start_phase(self.step_system, "sudo", ["-n", "bash", script, *args])

    def _begin_user_uninstall(self) -> None:
        self._set_status("Kullanıcı dosyaları kaldırılıyor…")
        self._start_phase(self.step_app, "bash", [str(INSTALL_SCRIPT), "--uninstall", "--yes"])

    def _begin_verify_uninstall(self) -> None:
        self._current_step = self.step_verify
        self.step_verify.set_state("running")
        self._set_status("Kaldırma doğrulanıyor…")
        QTimer.singleShot(0, self._do_verify_uninstall)

    def _do_verify_uninstall(self) -> None:
        if not self._busy:
            return
        ok, detail = verify_uninstall()
        if ok:
            self.step_verify.set_state("ok", "Tamamlandı")
            self._step_done_and_continue()
        else:
            self.step_verify.set_state("error", "Eksik")
            self._finish_operation(False, detail)

    # ------------------------------------------------------------ başlatma
    def _launch_app(self) -> None:
        py = venv_python()
        project = str(Path(__file__).resolve().parent)
        if py.exists():
            res = QProcess.startDetached(str(py), ["-m", "abrekoptimizer"], project)
        elif wrapper_path().exists():
            res = QProcess.startDetached(str(wrapper_path()), [])
        else:
            QMessageBox.warning(self, "Başlatılamadı", "Abrek Optimizer kurulu değil. Önce 'Kur / Güncelle'ye basın.")
            return
        ok = bool(res[0]) if isinstance(res, tuple) else bool(res)
        if not ok:
            QMessageBox.warning(self, "Başlatılamadı", "Abrek Optimizer başlatılamadı.")
        else:
            self._set_status("Uygulama başlatıldı.")

    def closeEvent(self, event: QCloseEvent) -> None:
        if self._busy:
            self._set_status("İşlem sürüyor — lütfen bekleyin…")
            event.ignore()
            return
        if self._env_proc is not None and self._env_proc.state() != QProcess.ProcessState.NotRunning:
            self._env_proc.kill()
            self._env_proc.waitForFinished(1000)
        super().closeEvent(event)


def main() -> int:
    app = QApplication(sys.argv)
    app.setApplicationName(f"{__app_name__} Kurulum")
    app.setApplicationDisplayName(f"{__app_name__} Kurulum")
    if theme is not None:
        theme.apply_theme(app)
    win = InstallerWindow()
    win.show()
    return app.exec()


if __name__ == "__main__":
    raise SystemExit(main())
