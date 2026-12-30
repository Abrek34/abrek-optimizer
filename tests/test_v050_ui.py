"""v0.5.0 UI/akış testleri (offscreen Qt): runtime fallback, FPS paneli, Doctor, GameTab farkı."""
from __future__ import annotations

import json
from types import SimpleNamespace

import pytest

QtWidgets = pytest.importorskip("PySide6.QtWidgets")
from PySide6.QtCore import QObject, Signal  # noqa: E402

from abrekoptimizer.core import doctor, privops, snapshot  # noqa: E402
from abrekoptimizer.core import gameopt as go  # noqa: E402


@pytest.fixture(scope="module")
def pkgmgr():
    from abrekoptimizer.core.pkgmanager import PackageManager

    return PackageManager.detect()


class _DummyWorker(QObject):
    done = Signal(object)
    failed = Signal(str)

    def isRunning(self):
        return False


class _SignalCollector:
    def __init__(self):
        self.events: list[bool] = []

    def __call__(self, ok: bool) -> None:
        self.events.append(ok)


@pytest.fixture
def command_signal():
    from abrekoptimizer.ui import runtime

    collector = _SignalCollector()
    runtime.signals.command_finished.connect(collector)
    yield collector.events
    runtime.signals.command_finished.disconnect(collector)


def _step(ops=None):
    from abrekoptimizer.ui.runtime import Step

    cmd = privops.Command(["sudo", "true"], ops=ops or [{"op": "scx_stop"}])
    return Step("Ayrıcalıklı adım", cmd)


def test_runtime_decline_helper_fallback_does_not_snapshot(monkeypatch, command_signal):
    from abrekoptimizer.ui import runtime

    calls: list[str] = []
    monkeypatch.setattr(runtime, "_helper_ready", lambda: False)
    monkeypatch.setattr(
        runtime.QMessageBox, "question",
        lambda *a, **k: calls.append("helper_q") or runtime.QMessageBox.No,
    )
    monkeypatch.setattr(
        runtime, "_capture_auto_snapshot",
        lambda *a, **k: calls.append("snap") or (True, None),
    )
    terminal: list = []
    monkeypatch.setattr(runtime, "run_in_terminal", lambda chain: terminal.append(chain) or True)
    outcome = runtime.run_steps(None, "Test", [_step()], snapshot_context="bağlam")
    assert not outcome.executed and not outcome.ok and not outcome.fallback
    assert calls == ["helper_q"]
    assert terminal == []
    assert command_signal == []


def test_runtime_fallback_success_records_operation_and_signal(monkeypatch, tmp_path, command_signal):
    from abrekoptimizer.ui import runtime

    calls: list = []
    snap_obj = snapshot.SystemSnapshot(name="auto_fallback")
    monkeypatch.setattr(runtime, "_helper_ready", lambda: False)
    monkeypatch.setattr(
        runtime.QMessageBox, "question",
        lambda *a, **k: calls.append("helper_q") or runtime.QMessageBox.Yes,
    )

    def fake_capture(parent, ctx):
        calls.append(("snap", ctx))
        return True, snap_obj

    monkeypatch.setattr(runtime, "_capture_auto_snapshot", fake_capture)

    def fake_terminal(chain):
        calls.append(("terminal", chain))
        return True

    monkeypatch.setattr(runtime, "run_in_terminal", fake_terminal)
    monkeypatch.setattr(runtime.go, "clear_status_cache", lambda: calls.append("cache"))
    monkeypatch.setattr(runtime.snap, "set_last_operation", lambda n, d: calls.append(("last_op", n, d)))
    monkeypatch.setattr(runtime.snap, "delete", lambda n: calls.append(("delete", n)))
    monkeypatch.setattr(runtime.history, "record", lambda *a, **k: calls.append(("history", a, k.get("ok"))))

    step = _step([{"op": "scx_stop"}])
    outcome = runtime.run_steps(None, "Plan Başlığı", [step], snapshot_context="Plan bağlamı")
    assert outcome.executed and outcome.ok and outcome.fallback
    assert outcome.snapshot_name == "auto_fallback"
    assert outcome.results == []
    assert command_signal == [True]
    assert calls[0] == "helper_q"
    assert calls[1] == ("snap", "Plan bağlamı")
    assert calls[2] == "cache"
    assert calls[3][0] == "terminal"
    # Terminal zinciri adım komutunu güvenli biçimde quote eder
    assert calls[3][1] == ["bash", "-lc", "sudo true"]
    assert ("last_op", "auto_fallback", "Plan Başlığı") in calls
    assert any(c[0] == "history" and c[2] is True for c in calls if isinstance(c, tuple))
    assert not any(isinstance(c, tuple) and c[0] == "delete" for c in calls)


def test_runtime_fallback_terminal_failure_deletes_snapshot(monkeypatch, command_signal):
    from abrekoptimizer.ui import runtime

    calls: list = []
    snap_obj = snapshot.SystemSnapshot(name="auto_fail")
    monkeypatch.setattr(runtime, "_helper_ready", lambda: False)
    monkeypatch.setattr(runtime.QMessageBox, "question", lambda *a, **k: runtime.QMessageBox.Yes)
    monkeypatch.setattr(runtime, "_capture_auto_snapshot", lambda *a, **k: (True, snap_obj))
    monkeypatch.setattr(runtime, "run_in_terminal", lambda chain: False)
    monkeypatch.setattr(runtime.go, "clear_status_cache", lambda: None)
    monkeypatch.setattr(runtime.snap, "set_last_operation", lambda n, d: calls.append(("set", n)))
    monkeypatch.setattr(runtime.snap, "delete", lambda n: calls.append(("delete", n)))
    monkeypatch.setattr(runtime.history, "record", lambda *a, **k: calls.append(("history", k.get("ok"))))

    outcome = runtime.run_steps(None, "Plan", [_step()], snapshot_context="ctx")
    assert not outcome.executed and not outcome.ok and outcome.fallback
    assert command_signal == [False]
    assert ("delete", "auto_fail") in calls
    assert not any(c[0] == "set" for c in calls)


def test_runtime_planrunner_success_and_failure(monkeypatch, command_signal):
    from abrekoptimizer.ui import runtime

    created: list[dict] = []
    snap_obj = snapshot.SystemSnapshot(name="auto_dlg")
    monkeypatch.setattr(runtime, "_helper_ready", lambda: True)
    monkeypatch.setattr(runtime, "_capture_auto_snapshot", lambda *a, **k: (True, snap_obj))
    monkeypatch.setattr(runtime.go, "clear_status_cache", lambda: None)
    last_ops: list = []
    monkeypatch.setattr(runtime.snap, "set_last_operation", lambda n, d: last_ops.append((n, d)))
    monkeypatch.setattr(runtime.snap, "delete", lambda n: last_ops.append(("delete", n)))
    history_calls: list = []
    monkeypatch.setattr(runtime.history, "record", lambda *a, **k: history_calls.append((a, k.get("ok"))))

    class FakeDialog:
        next_ok = True
        next_results = [{"label": "Ayrıcalıklı adım", "state": "ok", "ok": True, "skipped": False, "message": "tamam"}]

        def __init__(self, parent, title, steps, *, snapshot_label=""):
            self.title = title
            self.steps = steps
            self.snapshot_label = snapshot_label
            self.ok = False
            self.results = []
            created.append(self)

        def exec(self):
            self.ok = FakeDialog.next_ok
            self.results = FakeDialog.next_results
            return 0

        def export_results(self):
            return self.results

    monkeypatch.setattr(runtime, "PlanRunnerDialog", FakeDialog)

    steps = [_step(), _step([{"op": "scx_stop"}])]
    outcome = runtime.run_steps(None, "Başarılı Plan", steps, snapshot_context="ctx")
    assert outcome.executed and outcome.ok and not outcome.fallback
    assert outcome.snapshot_name == "auto_dlg" and len(outcome.results) == 1
    assert command_signal == [True]
    dlg = created[0]
    assert dlg.title == "Başarılı Plan"
    assert "auto_dlg" in dlg.snapshot_label
    assert len(dlg.steps) == 2 and all(s.ops for s in dlg.steps)
    assert last_ops == [("auto_dlg", "Başarılı Plan")]
    assert history_calls[-1][1] is True

    # Başarısız plan: snapshot yine "son işlem" olarak işaretlenir, silinmez, sinyal False.
    FakeDialog.next_ok = False
    FakeDialog.next_results = [{"label": "Ayrıcalıklı adım", "state": "failed", "ok": False, "skipped": False, "message": "hata"}]
    outcome = runtime.run_steps(None, "Başarısız Plan", steps, snapshot_context="ctx")
    assert outcome.executed and not outcome.ok
    assert command_signal == [True, False]
    assert last_ops[-1] == ("auto_dlg", "Başarısız Plan")
    assert all(op[0] != "delete" for op in last_ops)
    assert history_calls[-1][1] is False


def test_runtime_snapshot_failure_questions_and_empty_snapshot(monkeypatch, command_signal):
    from abrekoptimizer.ui import runtime

    created: list = []
    orig_capture = runtime._capture_auto_snapshot
    monkeypatch.setattr(runtime, "_helper_ready", lambda: True)
    monkeypatch.setattr(runtime, "_capture_auto_snapshot", lambda *a, **k: (False, None))
    outcome = runtime.run_steps(None, "İptal", [_step()], snapshot_context="ctx")
    assert not outcome.executed and created == []

    # Kullanıcı snapshot olmadan devam etmeyi seçerse plan çalışır, son işlem kaydı olmaz.
    monkeypatch.setattr(runtime, "_capture_auto_snapshot", lambda *a, **k: (True, None))
    monkeypatch.setattr(runtime.go, "clear_status_cache", lambda: None)
    monkeypatch.setattr(runtime.snap, "set_last_operation", lambda *a: created.append("unexpected"))
    monkeypatch.setattr(runtime.history, "record", lambda *a, **k: None)

    class FakeDialog:
        def __init__(self, parent, title, steps, *, snapshot_label=""):
            self.snapshot_label = snapshot_label
            self.ok = True
            created.append(snapshot_label)

        def exec(self):
            return 0

        def export_results(self):
            return []

    monkeypatch.setattr(runtime, "PlanRunnerDialog", FakeDialog)
    outcome = runtime.run_steps(None, "Snapshotsız", [_step()], snapshot_context="ctx")
    assert outcome.executed and outcome.ok and outcome.snapshot_name == ""
    assert created == ["", ]  # snapshot etiketi boş, set_last_operation çağrılmadı
    assert command_signal == [True]

    # capture_auto istisnası: kullanıcı Hayır derse devam etmez.
    monkeypatch.setattr(runtime, "_capture_auto_snapshot", orig_capture)
    monkeypatch.setattr(runtime.snap, "capture_auto", lambda *a, **k: (_ for _ in ()).throw(OSError("disk")))
    monkeypatch.setattr(runtime.QMessageBox, "question", lambda *a, **k: runtime.QMessageBox.No)
    monkeypatch.setattr(
        runtime.applog, "get",
        lambda *a, **k: SimpleNamespace(info=lambda *x, **y: None, exception=lambda *x, **y: None),
    )
    outcome = runtime.run_steps(None, "Hata", [_step()], snapshot_context="ctx")
    assert not outcome.executed
    assert command_signal == [True]

    # Evet derse snapshot'sız devam eder.
    monkeypatch.setattr(runtime.QMessageBox, "question", lambda *a, **k: runtime.QMessageBox.Yes)
    outcome = runtime.run_steps(None, "Hata2", [_step()], snapshot_context="ctx")
    assert outcome.executed and outcome.ok and outcome.snapshot_name == ""


def test_runtime_run_in_app_wraps_ops_and_skips_empty_steps(monkeypatch, command_signal):
    from abrekoptimizer.ui import runtime

    monkeypatch.setattr(runtime, "_helper_ready", lambda: True)
    seen: list = []

    class FakeDialog:
        def __init__(self, parent, title, steps, *, snapshot_label=""):
            seen.append((title, steps, snapshot_label))
            self.ok = True

        def exec(self):
            return 0

        def export_results(self):
            return []

    monkeypatch.setattr(runtime, "PlanRunnerDialog", FakeDialog)
    monkeypatch.setattr(runtime.history, "record", lambda *a, **k: None)
    monkeypatch.setattr(runtime.go, "clear_status_cache", lambda: None)

    ops = [{"op": "pkg_autoremove"}]
    outcome = runtime.run_in_app(None, "Paket", ["sudo", "pacman", "-Rns"], ops=ops)
    assert outcome.ok
    title, steps, label = seen[0]
    assert title == "Paket" and len(steps) == 1 and steps[0].ops == ops and label == ""
    assert isinstance(steps[0].command, privops.Command)
    events_before = len(command_signal)
    assert runtime.run_steps(None, "Boş", []) == runtime.RunOutcome(executed=False, ok=False)
    assert len(command_signal) == events_before


def test_game_tab_renders_score_delta_diff_and_notice_without_overwrite(qtbot, monkeypatch):
    from abrekoptimizer.ui import game_tab as game_mod

    monkeypatch.setattr(game_mod.GameModeTab, "reload", lambda self: None)
    monkeypatch.setattr(game_mod.history, "record", lambda *a, **k: None)
    monkeypatch.setattr(game_mod, "notify", lambda *a, **k: None)
    monkeypatch.setattr(game_mod.go, "ppd_available_profiles", lambda: set())
    monkeypatch.setattr(game_mod.go, "recommended_for_competitive_fps", lambda st: [])

    tab = game_mod.GameModeTab()
    qtbot.addWidget(tab)
    dummy = _DummyWorker()
    tab._worker = dummy
    dummy.done.connect(tab._render_status)
    tab._recommendations = [go.Recommendation("Eski öneri", "açıklama", [], "warn")]
    tab._pending_score = tab._health_score(tab._recommendations)  # 95
    tab._pre_apply_snapshot = snapshot.SystemSnapshot(
        name="auto_diff", swappiness=60, vm_max_map_count=65530,
        tcp_cc="cubic", tcp_qdisc="fq_codel", scx_running="", amd_gpu_level="",
        x3d_mode="", zram_active=False, cpu_governor="performance",
    )
    tab._notice_html = "<i>terminal uyarısı</i>"
    st = go.Status(
        kernel="6.12", swappiness=180, vm_max_map_count=65530,
        tcp_cc="cubic", tcp_qdisc="fq_codel", scx_running="", cpu_governor="performance",
    )
    dummy.done.emit(st)
    text = tab.rec_log.toPlainText()
    assert "Sistem zaten optimize" in text
    assert "Uygulama sonrası sağlık skoru" in text and "100/100" in text and "+5" in text
    assert "Uygulanan değişiklikler" in text and "Swappiness" in text
    assert "60" in text and "180" in text
    assert "terminal uyarısı" in text
    assert tab._pending_score is None and tab._pre_apply_snapshot is None
    assert tab._notice_html == ""


def test_fps_compare_panel_scan_compare_and_errors(qtbot, tmp_path, monkeypatch):
    from abrekoptimizer.ui import report_tab as report_mod

    logs_dir = tmp_path / "MangoHud"
    logs_dir.mkdir()
    older = logs_dir / "old.csv"
    newer = logs_dir / "new.csv"
    older.write_text("fps,frametime,gpu_load,cpu_load\n60,16.6,40,20\n60,16.6,40,20\n60,16.6,40,20\n")
    newer.write_text("fps,frametime,gpu_load,cpu_load\n75,13.3,55,25\n75,13.3,55,25\n75,13.3,55,25\n")
    older.touch()
    import os

    os.utime(older, (1_700_000_000, 1_700_000_000))
    os.utime(newer, (1_700_000_100, 1_700_000_100))
    monkeypatch.setattr(report_mod.fpslog, "find_logs", lambda: [newer, older])
    monkeypatch.setattr(report_mod.history, "record", lambda *a, **k: None)
    warnings: list = []
    monkeypatch.setattr(report_mod.QMessageBox, "warning", lambda *a, **k: warnings.append(a))

    panel = report_mod.FpsComparePanel()
    qtbot.addWidget(panel)
    logs = panel.scan_logs(select_defaults=True)
    assert logs == [newer, older]
    assert panel.after_combo.currentData() == str(newer)
    assert panel.before_combo.currentData() == str(older)

    cmp = panel.compare_selected()
    assert cmp is not None and panel.last_comparison is cmp
    assert panel.table.item(0, 1).text() == "60.0"
    assert panel.table.item(0, 2).text() == "75.0"
    assert "+15.0" in panel.table.item(0, 3).text()
    assert panel.table.item(1, 1).text() == "60.2"
    assert panel.table.item(1, 2).text() == "75.2"
    assert panel.table.item(6, 1).text() == "40.0%" and panel.table.item(6, 2).text() == "55.0%"
    assert "Sonuç" in panel.verdict_lbl.text() and "belirgin kazanç" in panel.verdict_lbl.text()
    assert "new.csv" in panel.summary_lbl.text()

    assert panel.compare_paths(str(tmp_path / "yok.csv"), str(newer)) is None
    assert panel.last_comparison is None
    assert warnings and warnings[-1][1] == "Log okunamadı"

    # Boş seçim uyarısı
    panel.before_combo.clear()
    panel.before_combo.addItem("—", "")
    assert panel.compare_selected() is None
    assert warnings[-1][1] == "Eksik seçim"

    no_logs_panel = report_mod.FpsComparePanel.__new__(report_mod.FpsComparePanel)
    # Yalnızca log yok etiketi davranışını doğrula
    monkeypatch.setattr(report_mod.fpslog, "find_logs", lambda: [])
    empty = report_mod.FpsComparePanel()
    qtbot.addWidget(empty)
    assert empty.before_combo.currentData() == ""
    assert "bulunamadı" in empty.before_combo.currentText()
    assert no_logs_panel is not None


def test_doctor_tab_renders_report_and_enables_copy(qtbot, monkeypatch):
    from abrekoptimizer.ui import doctor_tab as doctor_mod

    monkeypatch.setattr(doctor_mod.history, "record", lambda *a, **k: None)
    tab = doctor_mod.DoctorTab()
    qtbot.addWidget(tab)
    dummy = _DummyWorker()
    tab._worker = dummy
    dummy.done.connect(tab._render)
    report = doctor.DoctorReport(
        kernel="6.12",
        checks=[
            doctor.DoctorCheck("ok1", "Tamam kontrol", "ok", "iyi"),
            doctor.DoctorCheck("warn1", "Uyarı kontrol", "warn", "dikkat", "ipucu"),
            doctor.DoctorCheck("err1", "Hata kontrol", "error", "bozuk", "düzelt"),
        ],
    )
    dummy.done.emit(report)
    assert tab.report is report
    assert tab.copy_btn.isEnabled()
    assert tab.refresh_btn.isEnabled()
    assert "1 hata" in tab.summary_lbl.text() and "1 uyarı" in tab.summary_lbl.text()
    assert "3 tamam" not in tab.summary_lbl.text()
    assert tab.cards_layout.count() == 4  # 3 kart + stretch
    # Kart sıralaması: hata, uyarı, tamam (stretch son)
    first = tab.cards_layout.itemAt(0).widget()
    texts = [lbl.text() for lbl in first.findChildren(QtWidgets.QLabel)]
    assert any("Hata kontrol" in t for t in texts)
    data = json.loads(tab.report_json())
    assert data["summary"]["error"] == 1 and data["checks"][0]["id"] == "ok1"
    assert tab._loaded is True
    tab.mark_dirty()
    assert tab._loaded is False


def test_quick_search_turkish_fold_and_command_actions(qtbot, pkgmgr, tmp_path, monkeypatch):
    from abrekoptimizer import i18n
    from abrekoptimizer.core import update
    from abrekoptimizer.ui import main_window as mw_mod
    from abrekoptimizer.ui import quick_search as qs_mod

    monkeypatch.setattr(i18n, "CONFIG_DIR", tmp_path)
    monkeypatch.setattr(qs_mod, "fold_text", qs_mod.fold_text)
    assert qs_mod.fold_text("İstanbul ŞĞÜÖÇ ıI") == "istanbul sguoc ii"
    monkeypatch.setattr(update, "should_auto_check", lambda *a, **k: False)
    w = mw_mod.MainWindow(pkgmgr)
    qtbot.addWidget(w)
    dlg = w.create_quick_search_dialog()
    qtbot.addWidget(dlg)
    # Türkçe büyük harf duyarsız arama
    dlg.search_edit.setText("CS2")
    assert dlg._filtered and "Counter-Strike 2" in dlg.list.item(0).text()
    dlg.activate_current()
    from abrekoptimizer.ui.games_tab import GamesTab

    assert isinstance(w.tabs.currentWidget(), GamesTab)
    # Komut: güncelleme denetimini aç/kapat
    toggled: list[bool] = []
    monkeypatch.setattr(update, "set_update_check_enabled", lambda v: toggled.append(v))
    monkeypatch.setattr(w, "check_updates", lambda manual=True: toggled.append(("check", manual)))
    w._update_toggle_action.setChecked(False)
    w._toggle_update_from_search()
    assert toggled == [True, ("check", True)]
    w._toggle_update_from_search()
    assert toggled == [True, ("check", True), False]
    # Komut: Doctor'u aç
    dlg2 = w.create_quick_search_dialog()
    qtbot.addWidget(dlg2)
    dlg2.search_edit.setText("doctor")
    dlg2.activate_current()
    assert w.tabs.currentWidget() is w.tabs.widget(10)
    w.close()


def test_launch_abrek_wrapper_ordering_quote_and_validation():
    from abrekoptimizer.core.games import launch
    from abrekoptimizer.core.games.models import LaunchConfig

    cfg = LaunchConfig(
        env=(("PROTON_LOG", "1"), ("CUSTOM", "a b")),
        wrappers=("mangohud", "gamemoderun"),
        game_args=("--x", "-name", "a b"),
        abrek_wrap=True,
    )
    text = launch.build_launch_options(cfg, appid=730)
    assert text == (
        'PROTON_LOG=1 CUSTOM="a b" abrek-optimizer --game 730 '
        "gamemoderun mangohud %command% --x -name \"a b\""
    )
    assert launch.validate_launch(text) == []
    # Sarmalayıcı diğerlerinin önünde ve env sonrasında olmalı
    assert text.index("CUSTOM=") < text.index("abrek-optimizer") < text.index("gamemoderun")

    # AppID zorunlu ve pozitif
    with pytest.raises(ValueError):
        launch.build_launch_options(LaunchConfig(abrek_wrap=True))
    with pytest.raises(ValueError):
        launch.build_launch_options(LaunchConfig(abrek_wrap=True), appid=0)
    assert launch.validate_launch("abrek-optimizer --game 730 gamemoderun %command%") == []
    assert launch.validate_launch("abrek-optimizer --game 0 gamemoderun %command%") != []
    assert launch.validate_launch("abrek-optimizer --game abc %command%") != []
    assert launch.validate_launch("abrek-optimizer --game %command%") != []
    # Özel karakter içeren değerler güvenli quote edilir
    tricky = LaunchConfig(
        env=(("EVIL", '$(x) "q" `b` \\ $v'),), abrek_wrap=True,
    )
    out = launch.build_launch_options(tricky, appid=42)
    assert "%command%" in out and "abrek-optimizer --game 42" in out
    assert launch.validate_launch(out) == []


def test_planrunner_hides_helper_protocol_output(qtbot):
    from abrekoptimizer.ui import runtime

    dlg = runtime.PlanRunnerDialog(None, "Test", [_step()])
    qtbot.addWidget(dlg)
    dlg._finished = True  # test sırasında başlamasını engelle
    marker = 'İnsan satırı\n__ABREK_RESULT__ {"ok": false, "results": []}\n'
    dlg._active_kind = "helper"
    dlg._ingest_output(marker)
    assert dlg._batch_output == marker
    assert dlg.log.toPlainText() == ""
    dlg._active_kind = "user"
    dlg._ingest_output("kullanıcı çıktısı\n")
    assert "kullanıcı çıktısı" in dlg.log.toPlainText()


def test_cleaner_root_fallback_command_uses_sudo(qtbot, monkeypatch, tmp_path):
    from abrekoptimizer.core import cleaner
    from abrekoptimizer.ui import cleaner_tab as ct

    tab = ct.CleanerTab()
    qtbot.addWidget(tab)
    captured: dict = {}
    monkeypatch.setattr(ct.QMessageBox, "question", lambda *a, **k: ct.QMessageBox.Yes)
    monkeypatch.setattr(
        ct, "run_in_app",
        lambda parent, label, cmd, ops=None: captured.update(cmd=cmd, ops=ops) or SimpleNamespace(executed=False),
    )
    target = cleaner.CleanTarget(
        "Test önbelleği", [tmp_path], needs_root=True,
        root_op={"op": "clean_dir", "paths": ["/var/cache/pacman/pkg"]},
    )
    tab._clean_root(target)
    cmd = captured["cmd"]
    assert cmd[:2] == ["bash", "-lc"]
    assert f"sudo find {tmp_path}" in cmd[2]
    assert captured["ops"] == [{"op": "clean_dir", "paths": ["/var/cache/pacman/pkg"]}]

