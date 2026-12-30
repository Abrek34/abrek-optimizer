"""Abrek Optimizer UI yardımcıları: plan yürütme, ayrıcalıklı helper, bildirim.

Ayrıcalıklı işlemler (``.ops`` taşıyan :class:`Command` nesneleri) pkexec ile
çalışan root sahipli ``privhelper.py`` üzerinden yürütülür. Yardımcı kurulu
değilse kullanıcıya bilgi verilip terminalde ``sudo`` ile çalıştırma seçeneği
sunulur (NOPASSWD sudoers kuralı gerekmez).
"""
from __future__ import annotations

import contextlib
import shlex
import subprocess
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

from PySide6.QtCore import QObject, QProcess, Qt, QTimer, Signal
from PySide6.QtGui import QBrush, QColor, QIcon, QTextCursor
from PySide6.QtWidgets import (
    QAbstractItemView,
    QApplication,
    QDialog,
    QDialogButtonBox,
    QHBoxLayout,
    QHeaderView,
    QLabel,
    QMessageBox,
    QPlainTextEdit,
    QProgressBar,
    QPushButton,
    QTableWidget,
    QTableWidgetItem,
    QVBoxLayout,
)

from abrekoptimizer import __app_name__
from abrekoptimizer.core import applog, history
from abrekoptimizer.core import gameopt as go
from abrekoptimizer.core import snapshot as snap
from abrekoptimizer.core.privops import (
    Command,
    auth_error_message,
    build_request,
    command_ops,
    find_helper,
    parse_result,
    pkexec_path,
)
from abrekoptimizer.i18n import tr as _


class RuntimeSignals(QObject):
    """UI geneline yayınlanan çalışma olayları."""

    command_finished = Signal(bool)


signals = RuntimeSignals()


@dataclass
class Step:
    """Plan içindeki tek bir adım."""

    label: str
    command: list[str]
    ops: list[dict[str, Any]] = field(default_factory=list)

    def __post_init__(self) -> None:
        if not self.ops:
            self.ops = command_ops(self.command)


@dataclass
class RunOutcome:
    """run_steps sonucu."""

    executed: bool = False
    ok: bool = False
    snapshot_name: str = ""
    fallback: bool = False
    results: list[dict[str, Any]] = field(default_factory=list)


def confirm_and_run(
    parent, cmd: list[str], body: str | None = None, *,
    title: str | None = None, snapshot_context: str = "",
) -> bool:
    """Onay alır, komutu uygulama içi plan penceresinde (helper/pkexec ile) çalıştırır."""
    if body is None:
        body = _("Bu işlem sistemde değişiklik yapacak. Emin misiniz?")
    reply = QMessageBox.question(
        parent, _("Onayla"), body,
        QMessageBox.Yes | QMessageBox.No, QMessageBox.No,
    )
    if reply != QMessageBox.Yes:
        return False
    label = title or _("Sistem değişikliği")
    outcome = run_steps(
        parent, label, [Step(label=label, command=cmd)],
        snapshot_context=snapshot_context,
    )
    return outcome.executed and outcome.ok


def run_in_terminal(cmd: list[str]) -> bool:
    """Komutu konsol uygulamasında çalıştır (yardımcı yoksa yedek yol)."""
    log = applog.get("ui")
    joined = " ".join(shlex.quote(c) for c in cmd)
    log.info("terminal command: %s", joined)
    with contextlib.suppress(Exception):
        history.record("terminal_komut", joined[:200])
    full = f"{joined}; echo; read -p 'Bitti. Enter ile kapat...'"
    for term, args in (
        ("konsole", ["-e", "bash", "-lc", full]),
        ("kgx", ["-e", "bash", "-lc", full]),
        ("gnome-terminal", ["--", "bash", "-lc", full]),
        ("xterm", ["-e", "bash", "-lc", full]),
        ("alacritty", ["-e", "bash", "-lc", full]),
        ("kitty", ["bash", "-lc", full]),
    ):
        if __import__("shutil").which(term):
            subprocess.Popen([term, *args])
            log.info("terminal command started: %s", joined)
            return True
    # son çare: arkaplan
    try:
        subprocess.Popen(["bash", "-lc", full])
        log.warning("no terminal emulator found, command started in background: %s", joined)
        return True
    except OSError as e:
        log.exception("terminal command failed: %s", joined)
        QMessageBox.warning(None, _("Hata"), _("Komut çalıştırılamadı: {e}\n\nKomut: {cmd}").format(e=e, cmd=joined))
        return False


def shorten_detail(text: str, max_len: int = 2000) -> str:
    """QMessageBox detay metnini kısalt: ev dizinini ~ yap, çok uzun çıktıları budama."""
    text = text.replace(str(Path.home()), "~")
    if len(text) > max_len:
        text = text[:max_len] + " …"
    return text


class CommandDialog(QDialog):
    """Eski API uyumluluğu için basit tek komut penceresi."""

    def __init__(self, parent, title: str, cmd: list[str]):
        super().__init__(parent)
        self.setWindowTitle(title)
        self.resize(760, 420)
        self._cmd = cmd
        lay = QVBoxLayout(self)
        self.log = QPlainTextEdit()
        self.log.setReadOnly(True)
        lay.addWidget(self.log, 1)
        self.bar = QProgressBar()
        self.bar.setRange(0, 0)
        lay.addWidget(self.bar)
        self.buttons = QDialogButtonBox(QDialogButtonBox.Close)
        self.buttons.rejected.connect(self.reject)
        self.buttons.button(QDialogButtonBox.Close).setEnabled(False)
        lay.addWidget(self.buttons)

        self.proc = QProcess(self)
        self.proc.setProcessChannelMode(QProcess.MergedChannels)
        self.proc.readyReadStandardOutput.connect(self._on_out)
        self.proc.finished.connect(self._on_done)
        self.proc.start(cmd[0], cmd[1:])

    def _on_out(self):
        data = bytes(self.proc.readAllStandardOutput()).decode("utf-8", "replace")
        self.log.appendPlainText(data.rstrip("\n"))
        self._update_progress(data)

    def _update_progress(self, text: str):
        import re
        m = list(re.finditer(r"\((\d+)\s*/\s*(\d+)\)", text)) or list(re.finditer(r"\b(\d+)/(\d+)\b", text))
        if m:
            a, b = int(m[-1].group(1)), int(m[-1].group(2))
            if b > 0:
                self.bar.setRange(0, 100)
                self.bar.setValue(int(a * 100 / b))
                return
        p = list(re.finditer(r"(\d{1,3})\s*%", text))
        if p and ("Progress" in text or "]" in text):
            self.bar.setRange(0, 100)
            self.bar.setValue(min(100, int(p[-1].group(1))))

    def _on_done(self, code: int, _status):
        self.bar.setRange(0, 100)
        self.bar.setValue(100 if code == 0 else 0)
        self.log.appendPlainText(f"\n[çıkış kodu: {code}]")
        history.record("komut", " ".join(self._cmd[:3]), ok=code == 0)
        notify(_("İşlem tamamlandı"), f"{' '.join(self._cmd[:3])}... (kod {code})")
        self.buttons.button(QDialogButtonBox.Close).setEnabled(True)
        signals.command_finished.emit(code == 0)

    def closeEvent(self, ev):
        if self.proc and self.proc.state() == QProcess.Running:
            self.proc.kill()
            self.proc.waitForFinished(2000)
        super().closeEvent(ev)


# ---------------------------------------------------------------------------
# Plan yürütücü
# ---------------------------------------------------------------------------

_STATUS_TEXT = {
    "pending": "• Bekliyor",
    "running": "… Çalışıyor",
    "ok": "✓ Tamam",
    "failed": "✗ Hata",
    "skipped": "– Atlandı",
}
_STATUS_COLOR = {
    "pending": "#9aa0a6",
    "running": "#4c9aff",
    "ok": "#3fb950",
    "failed": "#f85149",
    "skipped": "#9aa0a6",
}


class PlanRunnerDialog(QDialog):
    """Adımları sırayla yürütür: helper işlemleri pkexec ile, diğerleri kullanıcı olarak.

    Helper çağrıları ardışık ayrıcalıklı adımlar için tek pkexec isteğinde birleştirilir
    (tek şifre sorması için). İlk hatada kalan adımlar atlanır.
    """

    def __init__(self, parent, title: str, steps: list[Step], *, snapshot_label: str = ""):
        super().__init__(parent)
        self.setWindowTitle(title)
        self.resize(840, 580)
        self.ok = False
        self._steps = [
            Step(s.label, list(s.command), list(s.ops) or command_ops(s.command))
            for s in steps
        ]
        n = len(self._steps)
        self._states = ["pending"] * n
        self._messages = [""] * n
        self._proc: QProcess | None = None
        self._active_kind: str | None = None
        self._active_batch: list[int] = []
        self._active_user_idx: int | None = None
        self._batch_owners: list[tuple[int, int, int]] = []
        self._batch_output = ""
        self._batch_total_ops = 0
        self._aborted = False
        self._finished = False
        self._handling_error = False

        lay = QVBoxLayout(self)
        if snapshot_label:
            snap_lbl = QLabel(snapshot_label)
            snap_lbl.setWordWrap(True)
            snap_lbl.setStyleSheet("color: #9aa0a6;")
            lay.addWidget(snap_lbl)

        self.table = QTableWidget(n, 3)
        self.table.setHorizontalHeaderLabels([_("Adım"), _("Durum"), _("Ayrıntı")])
        self.table.verticalHeader().setVisible(False)
        self.table.setEditTriggers(QAbstractItemView.NoEditTriggers)
        self.table.setSelectionMode(QAbstractItemView.NoSelection)
        self.table.setFocusPolicy(Qt.NoFocus)
        hdr = self.table.horizontalHeader()
        hdr.setSectionResizeMode(0, QHeaderView.ResizeToContents)
        hdr.setSectionResizeMode(1, QHeaderView.ResizeToContents)
        hdr.setSectionResizeMode(2, QHeaderView.Stretch)
        for i, st in enumerate(self._steps):
            self.table.setItem(i, 0, QTableWidgetItem(st.label))
            self.table.setItem(i, 1, QTableWidgetItem(_STATUS_TEXT["pending"]))
            self.table.setItem(i, 2, QTableWidgetItem(""))
            self.table.setRowHeight(i, 28)
        lay.addWidget(self.table, 2)

        self.log = QPlainTextEdit()
        self.log.setReadOnly(True)
        self.log.setPlaceholderText(_("Komut çıktıları burada görünür..."))
        self.log.setMaximumHeight(190)
        lay.addWidget(self.log, 1)

        self.bar = QProgressBar()
        self.bar.setRange(0, max(1, n))
        self.bar.setValue(0)
        self.bar.setFormat("%v/%m")
        lay.addWidget(self.bar)

        row = QHBoxLayout()
        row.addStretch(1)
        self.stop_btn = QPushButton(_("Durdur"))
        self.stop_btn.setEnabled(True)
        self.stop_btn.clicked.connect(self._stop_clicked)
        row.addWidget(self.stop_btn)
        self.close_btn = QPushButton(_("Kapat"))
        self.close_btn.setEnabled(False)
        self.close_btn.clicked.connect(self._on_close_clicked)
        row.addWidget(self.close_btn)
        lay.addLayout(row)

        QTimer.singleShot(0, self._run_next)

    # ---- tablo/log yardımcıları
    def _set_state(self, idx: int, state: str, message: str = "") -> None:
        self._states[idx] = state
        if message:
            self._messages[idx] = message
        item = self.table.item(idx, 1)
        if item is not None:
            item.setText(_STATUS_TEXT.get(state, state))
            item.setForeground(QBrush(QColor(_STATUS_COLOR.get(state, "#ffffff"))))
        detail = self.table.item(idx, 2)
        if detail is not None:
            detail.setText(self._messages[idx].splitlines()[0] if self._messages[idx] else "")
            detail.setToolTip(self._messages[idx])

    def _append_raw(self, text: str) -> None:
        if not text:
            return
        self.log.moveCursor(QTextCursor.End)
        self.log.insertPlainText(text)
        self.log.ensureCursorVisible()

    def _log_line(self, text: str) -> None:
        self.log.appendPlainText(text)

    def _progress(self) -> None:
        done = sum(1 for s in self._states if s in ("ok", "failed", "skipped"))
        self.bar.setValue(done)

    def export_results(self) -> list[dict[str, Any]]:
        return [
            {
                "label": self._steps[i].label,
                "state": self._states[i],
                "ok": self._states[i] == "ok",
                "skipped": self._states[i] == "skipped",
                "message": self._messages[i],
            }
            for i in range(len(self._steps))
        ]

    # ---- akış
    def _run_next(self) -> None:
        if self._finished:
            return
        if self._aborted:
            self._skip_remaining(_("Kullanıcı tarafından durduruldu."))
            self._finish(False)
            return
        pending = [i for i, s in enumerate(self._states) if s == "pending"]
        self._progress()
        if not pending:
            self._finish(all(s == "ok" for s in self._states))
            return
        i = pending[0]
        if self._steps[i].ops:
            batch: list[int] = []
            j = i
            while j < len(self._steps) and self._states[j] == "pending" and self._steps[j].ops:
                batch.append(j)
                j += 1
            self._start_helper_batch(batch)
        else:
            self._start_user_step(i)

    def _start_helper_batch(self, batch: list[int]) -> None:
        helper = find_helper()
        pkexec = pkexec_path()
        if helper is None or pkexec is None:
            msg = _(
                "Ayrıcalıklı yardımcı (privhelper) veya pkexec bulunamadı. "
                "Kurmak için: ./install.sh --system-only"
            )
            for idx in batch:
                self._set_state(idx, "failed", msg)
            self._skip_remaining(_("Yardımcı bulunamadığı için atlandı."))
            self._finish(False)
            return
        all_ops: list[dict[str, Any]] = []
        owners: list[tuple[int, int, int]] = []
        for idx in batch:
            self._set_state(idx, "running")
            start = len(all_ops)
            ops = self._steps[idx].ops
            owners.append((idx, start, len(ops)))
            all_ops.extend(ops)
        self._active_kind = "helper"
        self._active_batch = batch
        self._batch_owners = owners
        self._batch_total_ops = len(all_ops)
        self._batch_output = ""
        self._log_line(_("Ayrıcalıklı işlemler için kimlik doğrulama istenebilir..."))
        proc = QProcess(self)
        self._proc = proc
        proc.setProcessChannelMode(QProcess.MergedChannels)
        proc.readyReadStandardOutput.connect(self._read_proc)
        proc.finished.connect(self._on_proc_finished)
        proc.errorOccurred.connect(self._on_proc_error)
        proc.start(pkexec, [str(helper)])
        if not proc.waitForStarted(3000):
            code = proc.error()
            self._proc = None
            proc.blockSignals(True)
            proc.deleteLater()
            msg = _("Yardımcı başlatılamadı (QProcess hatası {code}).").format(code=code)
            self._fail_batch(msg)
            return
        proc.write(build_request(all_ops, stop_on_error=True).encode("utf-8"))
        proc.closeWriteChannel()

    def _start_user_step(self, idx: int) -> None:
        cmd = self._steps[idx].command
        if not cmd:
            self._set_state(idx, "ok", _("Yapılacak işlem yok"))
            self._run_next()
            return
        if "sudo" in cmd[:1]:
            # ops olmadan sudo içeren komut güvenli biçimde yürütülemez
            self._set_state(idx, "failed", _("Bu komut için ayrıcalıklı işlem tanımı eksik."))
            self._skip_remaining(_("Önceki hata nedeniyle atlandı."))
            self._finish(False)
            return
        self._set_state(idx, "running")
        self._active_kind = "user"
        self._active_user_idx = idx
        self._batch_output = ""
        self._log_line("$ " + " ".join(shlex.quote(str(c)) for c in cmd))
        proc = QProcess(self)
        self._proc = proc
        proc.setProcessChannelMode(QProcess.MergedChannels)
        proc.readyReadStandardOutput.connect(self._read_proc)
        proc.finished.connect(self._on_proc_finished)
        proc.errorOccurred.connect(self._on_proc_error)
        proc.start(cmd[0], [str(c) for c in cmd[1:]])
        if not proc.waitForStarted(3000):
            code = proc.error()
            self._proc = None
            proc.blockSignals(True)
            proc.deleteLater()
            self._set_state(idx, "failed", _("Komut başlatılamadı (QProcess hatası {code}).").format(code=code))
            self._skip_remaining(_("Önceki hata nedeniyle atlandı."))
            self._finish(False)

    def _ingest_output(self, data: str) -> None:
        if not data:
            return
        self._batch_output += data
        # Helper'ın ham stdout'u son satırda iç protokol işareti (__ABREK_RESULT__ JSON)
        # taşır; bunu kullanıcı log'una basmak yerine sonuçlar adım adım gösterilir.
        if self._active_kind != "helper":
            self._append_raw(data)

    def _read_proc(self) -> None:
        if self._proc is None:
            return
        self._ingest_output(bytes(self._proc.readAllStandardOutput()).decode("utf-8", "replace"))

    def _drain_proc(self) -> None:
        if self._proc is None:
            return
        self._ingest_output(bytes(self._proc.readAllStandardOutput()).decode("utf-8", "replace"))

    def _on_proc_error(self, error) -> None:
        if self._proc is None or self._handling_error:
            return
        if error == QProcess.FailedToStart:
            self._handling_error = True
            self._proc = None
            self._on_failed_to_start()

    def _on_failed_to_start(self) -> None:
        kind = self._active_kind
        msg = _("Süreç başlatılamadı.")
        if kind == "helper":
            self._fail_batch(msg)
        elif kind == "user" and self._active_user_idx is not None:
            self._active_kind = None
            self._set_state(self._active_user_idx, "failed", msg)
            self._skip_remaining(_("Önceki hata nedeniyle atlandı."))
            self._finish(False)

    def _on_proc_finished(self, code: int, _status) -> None:
        if self._handling_error and self._proc is None:
            return
        self._drain_proc()
        self._proc = None
        kind = self._active_kind
        self._active_kind = None
        if self._aborted:
            if kind == "helper":
                for idx in self._active_batch:
                    if self._states[idx] == "running":
                        self._set_state(idx, "skipped", _("Kullanıcı tarafından durduruldu."))
            elif kind == "user" and self._active_user_idx is not None and self._states[self._active_user_idx] == "running":
                self._set_state(self._active_user_idx, "skipped", _("Kullanıcı tarafından durduruldu."))
            self._skip_remaining(_("Kullanıcı tarafından durduruldu."))
            self._finish(False)
            return
        if kind == "helper":
            self._handle_helper_done(code, self._batch_output)
        elif kind == "user":
            self._handle_user_done(code)

    # ---- helper / kullanıcı adım sonuçları
    def _handle_helper_done(self, code: int, output: str) -> None:
        parsed = parse_result(output)
        batch = list(self._active_batch)
        if parsed is None:
            if code in (126, 127):
                msg = auth_error_message(code)
            else:
                msg = _("Yardımcıdan geçerli sonuç alınamadı (kod {code}).").format(code=code)
            self._fail_batch(msg)
            return
        res_list = parsed.get("results")
        by_index: dict[int, dict[str, Any]] = {}
        if isinstance(res_list, list):
            for r in res_list:
                if isinstance(r, dict) and isinstance(r.get("index"), int):
                    by_index[r["index"]] = r
        any_failed = False
        first_error = str(parsed.get("error") or "")
        for step_idx, start, count in self._batch_owners:
            ok = True
            all_skipped = True
            msgs: list[str] = []
            for k in range(start, start + count):
                r = by_index.get(k)
                if r is None:
                    ok = False
                    all_skipped = False
                    msgs.append(_("işlem sonucu eksik"))
                    continue
                msg = str(r.get("message") or "")
                if r.get("skipped"):
                    continue
                all_skipped = False
                if r.get("ok"):
                    if msg:
                        msgs.append(msg)
                else:
                    ok = False
                    msgs.append(msg or _("bilinmeyen hata"))
            joined = " | ".join(msgs)
            if ok and not all_skipped:
                self._set_state(step_idx, "ok", joined)
                self._log_line(_("✓ {label}: {msg}").format(label=self._steps[step_idx].label, msg=joined))
            elif all_skipped:
                self._set_state(step_idx, "skipped", _("Önceki hata nedeniyle atlandı."))
            else:
                any_failed = True
                self._set_state(step_idx, "failed", joined or _("Hata"))
                self._log_line(_("✗ {label}: {msg}").format(label=self._steps[step_idx].label, msg=joined or _("Hata")))
        if not any_failed and (first_error or not parsed.get("ok")):
            msg = first_error or _("Yardımcı işlemi başarısız oldu.")
            target = batch[0]
            self._set_state(target, "failed", msg)
            self._log_line(f"✗ {self._steps[target].label}: {msg}")
            any_failed = True
        self._progress()
        if any_failed:
            self._skip_remaining(_("Önceki hata nedeniyle atlandı."))
            self._finish(False)
        else:
            self._run_next()

    def _handle_user_done(self, code: int) -> None:
        idx = self._active_user_idx
        self._active_user_idx = None
        if idx is None:
            self._run_next()
            return
        if code == 0:
            self._set_state(idx, "ok", _("tamamlandı"))
            self._progress()
            self._run_next()
            return
        tail = self._batch_output.strip().splitlines()
        msg = tail[-1] if tail else _("Komut hata koduyla çıktı: {code}").format(code=code)
        self._set_state(idx, "failed", msg)
        self._progress()
        self._log_line(_("✗ {label}: {msg}").format(label=self._steps[idx].label, msg=msg))
        self._skip_remaining(_("Önceki hata nedeniyle atlandı."))
        self._finish(False)

    def _fail_batch(self, msg: str) -> None:
        batch = list(self._active_batch)
        self._active_kind = None
        if not batch:
            self._finish(False)
            return
        self._set_state(batch[0], "failed", msg)
        for idx in batch[1:]:
            self._set_state(idx, "skipped", _("Önceki hata nedeniyle atlandı."))
        self._log_line("✗ " + msg)
        self._skip_remaining(_("Önceki hata nedeniyle atlandı."))
        self._finish(False)

    def _skip_remaining(self, reason: str) -> None:
        for i, s in enumerate(self._states):
            if s == "pending":
                self._set_state(i, "skipped", reason)
        self._progress()

    def _finish(self, ok: bool) -> None:
        if self._finished:
            return
        self._finished = True
        self.ok = ok
        self._progress()
        self.stop_btn.setEnabled(False)
        self.close_btn.setEnabled(True)
        if ok:
            self._log_line(_("Tüm adımlar başarıyla tamamlandı."))
        else:
            self._log_line(_("İşlem tamamlanamadı; kalan adımlar atlandı."))
        self.close_btn.setDefault(True)
        self.close_btn.setFocus()

    # ---- kullanıcı etkileşimi
    def _stop_clicked(self) -> None:
        if self._finished:
            return
        self._aborted = True
        proc = self._proc
        if proc is not None and proc.state() != QProcess.NotRunning:
            self._log_line(_("Durduruluyor..."))
            proc.kill()
        else:
            self._on_proc_finished(-1, QProcess.CrashExit)

    def _on_close_clicked(self) -> None:
        if self.ok:
            self.accept()
        else:
            self.reject()

    def closeEvent(self, event) -> None:
        if not self._finished and self._proc is not None and self._proc.state() != QProcess.NotRunning:
            self._log_line(_("Önce Durdur'a basın."))
            event.ignore()
            return
        super().closeEvent(event)


# ---------------------------------------------------------------------------
# Üst düzey akış
# ---------------------------------------------------------------------------

def _helper_ready() -> bool:
    return find_helper() is not None and pkexec_path() is not None


def _steps_to_terminal_chain(steps: list[Step]) -> list[str]:
    parts: list[str] = []
    for st in steps:
        if not st.command:
            continue
        parts.append(" ".join(shlex.quote(str(c)) for c in st.command))
    chain = " && ".join(parts) if parts else "true"
    return ["bash", "-lc", chain]


def _capture_auto_snapshot(parent, context: str) -> tuple[bool, snap.SystemSnapshot | None]:
    """Otomatik snapshot alır. (devam_edilsin_mi, snapshot) döner."""
    try:
        s = snap.capture_auto(context)
        return True, s
    except Exception as e:  # noqa: BLE001
        applog.get("ui").exception("auto snapshot failed")
        reply = QMessageBox.question(
            parent, _("Snapshot alınamadı"),
            _("Uygulama öncesi otomatik snapshot alınamadı:\n{e}\n\n"
              "Snapshot olmadan devam edilsin mi?").format(e=e),
            QMessageBox.Yes | QMessageBox.No, QMessageBox.No,
        )
        return reply == QMessageBox.Yes, None


def run_steps(
    parent, title: str, steps: list[Step], *,
    snapshot_context: str | None = None,
) -> RunOutcome:
    """Adımları çalıştırır; isteğe bağlı olarak önce otomatik snapshot alır.

    ``snapshot_context is not None`` ise uygulama öncesi otomatik snapshot alınır
    ve başarılı/başarısız tüm çalıştırmalarda "son işlemi geri al" için kaydedilir.
    """
    steps = [s for s in steps if s.command]
    if not steps:
        return RunOutcome(executed=False, ok=False)

    needs_helper = any(s.ops for s in steps)
    log = applog.get("ui")
    log.info("plan: %s (%d adım, helper=%s)", title, len(steps), needs_helper)

    # Helper yoksa: snapshot almadan önce kullanıcıya sor; terminal yedek yolu.
    fallback_terminal = False
    if needs_helper and not _helper_ready():
        reply = QMessageBox.question(
            parent, _("Ayrıcalıklı yardımcı kurulu değil"),
            _(
                "Ayrıcalıklı işlemler için pkexec tabanlı güvenli yardımcı (privhelper) "
                "kurulu değil.\n\nİşlemler terminalde sudo şifresiyle çalıştırılabilir. "
                "Güvenli ve uygulama içi kullanım için bir kez şunu çalıştırın:\n"
                "    ./install.sh --system-only\n\nTerminalde çalıştırılsın mı?"
            ),
            QMessageBox.Yes | QMessageBox.No, QMessageBox.No,
        )
        if reply != QMessageBox.Yes:
            return RunOutcome(executed=False, ok=False)
        fallback_terminal = True

    snapshot_label = ""
    snapshot_name = ""
    if snapshot_context is not None:
        proceed, s = _capture_auto_snapshot(parent, snapshot_context or title)
        if not proceed:
            return RunOutcome(executed=False, ok=False)
        if s is not None:
            snapshot_name = s.name
            snapshot_label = _("Uygulama öncesi otomatik snapshot alındı: {name}").format(name=s.name)

    if fallback_terminal:
        go.clear_status_cache()
        started = run_in_terminal(_steps_to_terminal_chain(steps))
        if started:
            if snapshot_name:
                snap.set_last_operation(snapshot_name, title)
            history.record("terminal_plan", f"{title} ({len(steps)} adım)", ok=True)
            signals.command_finished.emit(True)
        else:
            if snapshot_name:
                snap.delete(snapshot_name)
            history.record("terminal_plan", f"{title} ({len(steps)} adım)", ok=False)
            signals.command_finished.emit(False)
        return RunOutcome(
            executed=started, ok=started, snapshot_name=snapshot_name,
            fallback=True, results=[],
        )

    dlg = PlanRunnerDialog(parent, title, steps, snapshot_label=snapshot_label)
    dlg.exec()
    outcome = RunOutcome(
        executed=True, ok=bool(dlg.ok), snapshot_name=snapshot_name,
        fallback=False, results=dlg.export_results(),
    )
    if snapshot_name:
        snap.set_last_operation(snapshot_name, title)
    ok_count = sum(1 for r in outcome.results if r.get("ok"))
    history.record(
        "islem_plani",
        _("{title}: {ok}/{total} adım").format(title=title, ok=ok_count, total=len(steps)),
        ok=outcome.ok,
    )
    log.info("plan finished: %s ok=%s (%d/%d)", title, outcome.ok, ok_count, len(steps))
    go.clear_status_cache()
    signals.command_finished.emit(outcome.ok)
    return outcome


def run_in_app(
    parent, title: str, cmd: list[str], *,
    ops: list[dict[str, Any]] | None = None, snapshot_context: str | None = None,
) -> RunOutcome:
    """Tek komutu uygulama içi plan penceresinde çalıştırır (örn. paket kaldırma)."""
    command = Command(list(cmd), ops=ops) if ops else cmd
    step = Step(label=title, command=command)
    return run_steps(parent, title, [step], snapshot_context=snapshot_context)


_TRAY = None


def notify(title: str, message: str) -> None:
    """Sistem tepsisi bildirimi (tray yoksa sade şekilde yoksay)."""
    global _TRAY
    try:
        from PySide6.QtWidgets import QSystemTrayIcon
        app = QApplication.instance()
        if app is None:
            return
        if _TRAY is None:
            icon = QIcon.fromTheme("abrek-optimizer")
            if icon.isNull():
                icon = app.windowIcon()
            _TRAY = QSystemTrayIcon(icon, app)
            _TRAY.setToolTip(__app_name__)
            _TRAY.show()
        _TRAY.showMessage(title, message, QSystemTrayIcon.Information, 4000)
    except Exception:
        pass
