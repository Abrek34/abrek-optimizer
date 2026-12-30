"""Kurulum betikleri (install.sh / install-gui.sh) ve installer.py testleri."""
from __future__ import annotations

import importlib.util
import os
import shutil
import subprocess
import sys
from pathlib import Path

import pytest

pytest.importorskip("PySide6.QtWidgets")
from PySide6.QtWidgets import QDialog, QMessageBox  # noqa: E402

ROOT = Path(__file__).resolve().parents[1]
INSTALL_SH = ROOT / "install.sh"
INSTALL_GUI_SH = ROOT / "install-gui.sh"
RUN_SH = ROOT / "run.sh"

FAKE_INSTALL_SH = """#!/usr/bin/env bash
set -euo pipefail
PROJECT_DIR="$(cd "$(dirname "$0")" && pwd)"
case "${1:-}" in
  --check-missing)
    echo "pm pacman"
    echo "distro TestLinux"
    echo "python 1"
    echo "venv 1"
    if [ -n "${FAKE_HELPER_PATH:-}" ] && [ -f "$FAKE_HELPER_PATH" ]; then
      echo "helper 1"
    else
      echo "helper 0"
    fi
    ;;
  --system-only)
    echo "[Fake] sistem: $*"
    if [[ " $* " != *" --skip-helper "* ]] && [ -n "${FAKE_HELPER_PATH:-}" ]; then
      mkdir -p "$(dirname "$FAKE_HELPER_PATH")"
      printf '#!/usr/bin/python3\\n' > "$FAKE_HELPER_PATH"
      chmod 0755 "$FAKE_HELPER_PATH"
    fi
    ;;
  --remove-helper)
    echo "[Fake] yardimci kaldiriliyor"
    rm -f "${FAKE_HELPER_PATH:-/nonexistent-abrek-helper}"
    ;;
  --yes)
    echo "[Fake] kullanici kurulumu basliyor"
    if [ "${FAKE_FAIL_INSTALL:-0}" = "1" ]; then
      echo "sahte hata" >&2
      exit 7
    fi
    mkdir -p "$PROJECT_DIR/.venv/bin" "$HOME/.local/bin" "$HOME/.local/share/applications" \\
      "$HOME/.local/share/icons/hicolor/scalable/apps"
    printf '#!/bin/sh\\nexit 0\\n' > "$PROJECT_DIR/.venv/bin/python"
    chmod +x "$PROJECT_DIR/.venv/bin/python"
    printf '#!/bin/sh\\nexit 0\\n' > "$HOME/.local/bin/abrek-optimizer"
    chmod +x "$HOME/.local/bin/abrek-optimizer"
    echo "[desktop]" > "$HOME/.local/share/applications/AbrekOptimizer.desktop"
    echo "<svg/>" > "$HOME/.local/share/icons/hicolor/scalable/apps/abrek-optimizer.svg"
    echo "[Fake] kurulum tamam"
    ;;
  --uninstall)
    echo "[Fake] kaldiriliyor"
    rm -rf "$PROJECT_DIR/.venv" "$HOME/.local/bin/abrek-optimizer" \\
      "$HOME/.local/share/applications/AbrekOptimizer.desktop" \\
      "$HOME/.local/share/icons/hicolor/scalable/apps/abrek-optimizer.svg"
    echo "[Fake] kaldirma tamam"
    ;;
esac
"""


def _run(cmd: list[str], **kwargs) -> subprocess.CompletedProcess[str]:
    kwargs.setdefault("capture_output", True)
    kwargs.setdefault("text", True)
    kwargs.setdefault("timeout", 90)
    kwargs.setdefault("check", False)
    kwargs.setdefault("stdin", subprocess.DEVNULL)
    return subprocess.run(cmd, **kwargs)


def _load_installer(path: Path = ROOT / "installer.py", name: str = "installer_unit"):
    spec = importlib.util.spec_from_file_location(name, path)
    assert spec is not None and spec.loader is not None
    mod = importlib.util.module_from_spec(spec)
    # dataclass çözümlemesi modülün sys.modules'ta kayıtlı olmasını gerektirir.
    sys.modules[name] = mod
    spec.loader.exec_module(mod)
    return mod


# ---------------------------------------------------------------------------
# Kabuk betikleri
# ---------------------------------------------------------------------------

@pytest.mark.parametrize("script", [INSTALL_SH, INSTALL_GUI_SH, RUN_SH])
def test_shell_scripts_syntax(script):
    proc = _run(["bash", "-n", str(script)])
    assert proc.returncode == 0, proc.stderr


def test_install_help_and_unknown_option():
    proc = _run(["bash", str(INSTALL_SH), "--help"])
    assert proc.returncode == 0
    assert "--gaming-tools" in proc.stdout
    assert "--uninstall" in proc.stdout
    assert "--install-helper" in proc.stdout
    assert "--remove-helper" in proc.stdout
    assert "--skip-helper" in proc.stdout
    assert "--sudoers" not in proc.stdout
    proc = _run(["bash", str(INSTALL_SH), "--boyle-bir-secenek-yok"])
    assert proc.returncode == 2
    assert "Bilinmeyen seçenek" in proc.stderr
    # Eski NOPASSWD sudoers seçeneği artık kabul edilmez.
    proc = _run(["bash", str(INSTALL_SH), "--sudoers"])
    assert proc.returncode == 2
    # install.sh NOPASSWD kuralı yazmamalı; yalnızca eski kuralı temizler.
    script = INSTALL_SH.read_text(encoding="utf-8")
    assert "NOPASSWD:" not in script
    assert "ALL=(ALL" not in script
    assert "90-abrek-optimizer" in script
    assert "privhelper" in script


def test_check_missing_machine_readable():
    proc = _run(["bash", str(INSTALL_SH), "--check-missing"])
    assert proc.returncode == 0, proc.stderr
    lines = [ln.strip() for ln in proc.stdout.splitlines() if ln.strip()]
    keys = [ln.split()[0] for ln in lines]
    for required in ("pm", "distro", "python", "venv", "helper"):
        assert required in keys
    for line in lines:
        parts = line.split()
        if parts[0] == "missing":
            assert len(parts) == 3
            assert parts[1] in {"core", "qt", "gaming"}
        if parts[0] == "helper":
            assert len(parts) == 2 and parts[1] in {"0", "1"}
    # Python her ortamda bulunmalı (testler python ile çalışıyor)
    assert any(ln == "python 1" for ln in lines)
    assert any(ln == "venv 1" for ln in lines)


def test_uninstall_removes_user_files_but_keeps_project(tmp_path):
    proj = tmp_path / "proj"
    (proj / "assets").mkdir(parents=True)
    shutil.copy2(INSTALL_SH, proj / "install.sh")
    shutil.copy2(ROOT / "AbrekOptimizer.desktop", proj / "AbrekOptimizer.desktop")
    (proj / "assets" / "abrek-optimizer.svg").write_text("<svg/>", encoding="utf-8")
    (proj / ".venv" / "bin").mkdir(parents=True)
    (proj / ".venv" / "pyvenv.cfg").write_text("home = /usr/bin\n", encoding="utf-8")
    (proj / ".venv" / "bin" / "python").write_text("", encoding="utf-8")

    home = tmp_path / "home"
    targets = [
        home / ".local" / "bin" / "abrek-optimizer",
        home / ".local" / "share" / "applications" / "AbrekOptimizer.desktop",
        home / ".local" / "share" / "icons" / "hicolor" / "scalable" / "apps" / "abrek-optimizer.svg",
    ]
    for target in targets:
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text("x", encoding="utf-8")

    env = {**os.environ, "HOME": str(home)}
    proc = _run(["bash", str(proj / "install.sh"), "--uninstall", "--yes", "--keep-venv"], env=env)
    assert proc.returncode == 0, proc.stderr
    assert all(not target.exists() for target in targets)
    assert (proj / ".venv").exists()
    assert (proj / "install.sh").exists()
    assert "Kaldırma tamam" in proc.stdout

    for target in targets:
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text("x", encoding="utf-8")
    proc = _run(["bash", str(proj / "install.sh"), "--uninstall", "--yes"], env=env)
    assert proc.returncode == 0, proc.stderr
    assert all(not target.exists() for target in targets)
    assert not (proj / ".venv").exists()
    assert (proj / "install.sh").exists()


# ---------------------------------------------------------------------------
# installer.py yardımcıları
# ---------------------------------------------------------------------------

def test_parse_check_output():
    mod = _load_installer()
    text = "\n".join(
        [
            "pm pacman",
            "distro CachyOS Linux",
            "python 1",
            "venv 0",
            "helper 1",
            "missing core python-pip",
            "missing qt libxcb-cursor0",
            "missing qt xcb-util-cursor",
            "missing gaming gamemode",
            "",
        ]
    )
    env = mod.parse_check_output(text)
    assert env.loaded
    assert env.pm == "pacman"
    assert env.distro == "CachyOS Linux"
    assert env.python_ok is True
    assert env.venv_ok is False
    assert env.helper_ok is True
    assert env.missing == {
        "core": ["python-pip"],
        "qt": ["libxcb-cursor0", "xcb-util-cursor"],
        "gaming": ["gamemode"],
    }
    # helper satırı yoksa güvenli varsayılan: kurulu değil
    assert mod.parse_check_output("pm pacman\npython 1\nvenv 1\n").helper_ok is False


def test_missing_selection_and_system_phase_logic():
    mod = _load_installer()
    env = mod.EnvInfo(
        loaded=True,
        pm="apt-get",
        python_ok=True,
        venv_ok=True,
        helper_ok=True,
        missing={"core": ["python3-pip"], "qt": ["libxcb-cursor0"], "gaming": ["gamemode"]},
    )
    assert mod.missing_for_selection(env, gaming=False) == ["python3-pip", "libxcb-cursor0"]
    assert mod.missing_for_selection(env, gaming=True) == ["python3-pip", "libxcb-cursor0", "gamemode"]
    assert mod.system_phase_needed(env, gaming=False, helper=False) is True
    assert mod.system_phase_needed(env, gaming=True, helper=True) is True
    # Eksik yok, yardımcı kurulu ve istenmiyor → sistem aşaması gerekmez
    clean = mod.EnvInfo(
        loaded=True, pm="pacman", helper_ok=True,
        missing={"core": [], "qt": [], "gaming": ["irqbalance"]},
    )
    assert mod.system_phase_needed(clean, gaming=False, helper=False) is False
    assert mod.system_phase_needed(clean, gaming=True, helper=False) is True
    assert mod.system_phase_needed(clean, gaming=False, helper=True) is False
    # Yardımcı eksikse ve isteniyorsa paketler kurulu olsa bile sistem aşaması gerekir
    no_helper = mod.EnvInfo(
        loaded=True, pm="pacman", helper_ok=False,
        missing={"core": [], "qt": [], "gaming": []},
    )
    assert mod.system_phase_needed(no_helper, gaming=False, helper=True) is True
    assert mod.system_phase_needed(no_helper, gaming=False, helper=False) is False
    # Paket yöneticisi yoksa ya da ortam bilinmiyorsa
    nopm = mod.EnvInfo(loaded=True, pm="", helper_ok=True)
    assert mod.system_phase_needed(nopm, gaming=True, helper=False) is False
    assert mod.system_phase_needed(mod.EnvInfo(loaded=False), gaming=False, helper=False) is True
    assert mod.system_phase_needed(mod.EnvInfo(loaded=True, error="x"), gaming=False, helper=False) is True


def test_build_system_args():
    mod = _load_installer()
    assert mod.build_system_args(False, False) == ["--system-only", "--yes", "--skip-helper"]
    assert mod.build_system_args(True, False) == ["--system-only", "--yes", "--gaming-tools", "--skip-helper"]
    assert mod.build_system_args(False, True) == ["--system-only", "--yes"]
    assert mod.build_system_args(True, True) == ["--system-only", "--yes", "--gaming-tools"]
    joined = " ".join(mod.build_system_args(True, True))
    assert "--sudoers" not in joined and "NOPASSWD" not in joined


def test_helper_trusted_rejects_symlink_and_non_root(tmp_path):
    mod = _load_installer()
    helper = tmp_path / "privhelper.py"
    helper.write_text("#!/usr/bin/python3\n", encoding="utf-8")
    helper.chmod(0o755)
    # Geçici dizin kullanıcıya ait (root değil) → güvenilmez
    assert mod.helper_trusted(helper) is False
    link = tmp_path / "link.py"
    link.symlink_to(helper)
    assert mod.helper_trusted(link) is False
    assert mod.helper_trusted(tmp_path / "missing.py") is False


# ---------------------------------------------------------------------------
# installer.py GUI (sahte install.sh + geçici HOME ile uçtan uca)
# ---------------------------------------------------------------------------

def _prepare_fake_env(tmp_path: Path, monkeypatch, name: str):
    proj = tmp_path / "proj"
    (proj / "assets").mkdir(parents=True)
    shutil.copy2(ROOT / "installer.py", proj / "installer.py")
    shutil.copy2(ROOT / "AbrekOptimizer.desktop", proj / "AbrekOptimizer.desktop")
    (proj / "assets" / "abrek-optimizer.svg").write_text("<svg/>", encoding="utf-8")
    fake = proj / "install.sh"
    fake.write_text(FAKE_INSTALL_SH, encoding="utf-8")
    fake.chmod(0o755)
    home = tmp_path / "home"
    home.mkdir()
    monkeypatch.setenv("HOME", str(home))
    monkeypatch.setenv("XDG_STATE_HOME", str(tmp_path / "state"))
    fake_helper = tmp_path / "usr-lib" / "abrek-optimizer" / "privhelper.py"
    monkeypatch.setenv("FAKE_HELPER_PATH", str(fake_helper))
    mod = _load_installer(proj / "installer.py", name)
    monkeypatch.setattr(mod, "HELPER_PATH", fake_helper)
    monkeypatch.setattr(mod, "LEGACY_SUDOERS_FILE", tmp_path / "etc" / "90-abrek-optimizer")
    # Test ortamında gerçek sudo çağrısı yapmadan root akışını doğrula.
    monkeypatch.setattr(mod.os, "geteuid", lambda: 0)
    assert fake == mod.INSTALL_SCRIPT
    return mod, proj, home


def _patch_message_boxes(monkeypatch, messages: list[tuple[str, str, str]]):
    def make(kind: str, ret):
        def handler(_parent, title, text, *args, **kwargs):
            messages.append((kind, title, text))
            return ret

        return handler

    monkeypatch.setattr(QMessageBox, "information", make("info", QMessageBox.StandardButton.Ok))
    monkeypatch.setattr(QMessageBox, "critical", make("crit", QMessageBox.StandardButton.Ok))
    monkeypatch.setattr(QMessageBox, "warning", make("warn", QMessageBox.StandardButton.Ok))
    monkeypatch.setattr(QMessageBox, "question", make("question", QMessageBox.StandardButton.Yes))


def test_installer_gui_full_install_and_uninstall_flow(qtbot, tmp_path, monkeypatch):
    mod, proj, home = _prepare_fake_env(tmp_path, monkeypatch, "installer_flow")
    messages: list[tuple[str, str, str]] = []
    _patch_message_boxes(monkeypatch, messages)

    win = mod.InstallerWindow()
    qtbot.addWidget(win)
    with qtbot.waitSignal(win.env_loaded, timeout=15000) as sig:
        win.show()
    env = sig.args[0]
    assert env.pm == "pacman"
    assert env.distro == "TestLinux"
    assert win.env_chip.text() == "TestLinux · pacman"
    assert "Sistem paketleri kurulu" in win.sys_info.text()
    assert win.install_btn.isEnabled()
    assert not win.uninstall_btn.isEnabled()

    assert env.helper_ok is False
    assert "ayrıcalıklı yardımcı kurulacak" in win.sys_info.text()
    assert win.helper_chk.isChecked()
    assert "NOPASSWD sudoers yazılmaz" in win.helper_info.text()

    # Sistem paketleri kutusu alt seçenekleri yönetir
    win.sys_chk.setChecked(False)
    assert not win.gaming_chk.isEnabled()
    assert not win.helper_chk.isEnabled()
    win.sys_chk.setChecked(True)
    assert win.gaming_chk.isEnabled()
    assert win.helper_chk.isEnabled()

    # --- Kurulum ---
    win._start_install()
    qtbot.waitUntil(
        lambda: not win._busy and (home / ".local" / "bin" / "abrek-optimizer").exists() and win._env_proc is None,
        timeout=20000,
    )
    assert win.progress.value() == 3
    assert win.step_system.state_lbl.text() == "Tamamlandı"
    assert win.step_app.state_lbl.text() == "Tamamlandı"
    assert win.step_verify.state_lbl.text() == "Tamamlandı"
    assert win.status_lbl.text() == "Kurulum tamamlandı ✓"
    assert win.install_btn.text() == "Yeniden Kur / Onar"
    assert win.launch_btn.isEnabled()
    assert win.uninstall_btn.isEnabled()
    log_text = win.log.toPlainText()
    assert "[Fake] sistem: --system-only --yes" in log_text
    assert "--sudoers" not in log_text
    assert "[Fake] kullanici kurulumu basliyor" in log_text
    assert any(kind == "info" for kind, *_ in messages)
    fake_helper = tmp_path / "usr-lib" / "abrek-optimizer" / "privhelper.py"
    assert fake_helper.exists()
    assert win.env.helper_ok is True
    log_file = tmp_path / "state" / "abrek-optimizer" / "install.log"
    assert log_file.exists()
    saved = log_file.read_text(encoding="utf-8")
    assert "TAMAMLANDI" in saved
    assert "[Fake] kurulum tamam" in saved

    # --- Kaldırma ---
    messages.clear()
    win._confirm_uninstall()
    qtbot.waitUntil(
        lambda: not win._busy and not (home / ".local" / "bin" / "abrek-optimizer").exists() and win._env_proc is None,
        timeout=20000,
    )
    assert win.progress.value() == 3
    assert win.step_system.state_lbl.text() == "Tamamlandı"
    assert win.step_app.state_lbl.text() == "Tamamlandı"
    assert win.step_verify.state_lbl.text() == "Tamamlandı"
    assert win.status_lbl.text() == "Kaldırma tamamlandı."
    assert win.install_btn.text() == "Kur / Güncelle"
    assert not win.launch_btn.isEnabled()
    assert not win.uninstall_btn.isEnabled()
    assert not (proj / ".venv").exists()
    assert not fake_helper.exists()
    assert any(kind == "info" for kind, *_ in messages)


def test_installer_gui_failure_flow(qtbot, tmp_path, monkeypatch):
    mod, _proj, _home = _prepare_fake_env(tmp_path, monkeypatch, "installer_fail")
    messages: list[tuple[str, str, str]] = []
    _patch_message_boxes(monkeypatch, messages)
    monkeypatch.setenv("FAKE_FAIL_INSTALL", "1")

    win = mod.InstallerWindow()
    qtbot.addWidget(win)
    with qtbot.waitSignal(win.env_loaded, timeout=15000):
        win.show()
    win._start_install()
    qtbot.waitUntil(
        lambda: not win._busy and win._env_proc is None and any(k == "crit" for k, *_ in messages),
        timeout=20000,
    )
    assert win.step_system.state_lbl.text() == "Tamamlandı"
    assert win.step_app.state_lbl.text() == "Hata"
    assert win.step_verify.state_lbl.text() == "Bekliyor"
    assert "tamamlanamadı" in win.status_lbl.text()
    assert win.install_btn.text() == "Kur / Güncelle"
    assert "sahte hata" in win.log.toPlainText()
    assert "çıkış kodu 7" in win.log.toPlainText()
    saved = (tmp_path / "state" / "abrek-optimizer" / "install.log").read_text(encoding="utf-8")
    assert "BAŞARISIZ" in saved


def test_installer_small_widgets(qtbot):
    mod = _load_installer()
    dlg = mod.SudoDialog(message="Test mesajı")
    qtbot.addWidget(dlg)
    assert not dlg.error_lbl.isVisible()
    dlg.edit.setText("gizli")
    dlg._accept()
    assert dlg.result() == QDialog.DialogCode.Accepted
    assert dlg.password == "gizli"

    dlg2 = mod.SudoDialog(error="Hatalı şifre")
    qtbot.addWidget(dlg2)
    assert not dlg2.error_lbl.isHidden()

    step = mod.StepRow("Adım")
    qtbot.addWidget(step)
    step.set_state("ok")
    assert step.state_lbl.text() == "Tamamlandı"
    step.set_state("error")
    assert step.state_lbl.text() == "Hata"
    step.set_title("Yeni başlık")
    assert step.title_lbl.text() == "Yeni başlık"
