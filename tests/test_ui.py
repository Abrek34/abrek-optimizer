"""UI duman testleri (offscreen Qt)."""
from __future__ import annotations

import pytest

QtWidgets = pytest.importorskip("PySide6.QtWidgets")
from PySide6.QtWidgets import QTabWidget  # noqa: E402

from abrekoptimizer.core.pkgmanager import PackageManager  # noqa: E402


@pytest.fixture(scope="session")
def pkgmgr():
    return PackageManager.detect()


def test_main_window_has_ten_tabs(qtbot, pkgmgr):
    from abrekoptimizer.ui.main_window import MainWindow
    w = MainWindow(pkgmgr)
    qtbot.addWidget(w)
    tabs = w.findChild(QTabWidget)
    assert tabs is not None
    assert tabs.count() == 10
    labels = [tabs.tabText(i) for i in range(tabs.count())]
    assert "Oyun Profilleri" in labels
    # worker'ların bitmesini bekle (kapatırken abort olmaması için)
    qtbot.wait(2000)


def test_main_window_remembers_tab_and_has_view_menu(qtbot, pkgmgr, tmp_path, monkeypatch):
    from abrekoptimizer import i18n
    from abrekoptimizer.ui.main_window import MainWindow, load_ui_state, save_ui_state

    monkeypatch.setattr(i18n, "CONFIG_DIR", tmp_path)
    save_ui_state({"geometry": "", "tab": 4})
    w = MainWindow(pkgmgr)
    qtbot.addWidget(w)
    assert w.tabs.currentIndex() == 4
    # Görünüm menüsü: 10 sekme + Ctrl+1..Ctrl+0 kısayolları
    view_menu = next(a.menu() for a in w.menuBar().actions() if a.text() == "Görünüm")
    acts = view_menu.actions()
    assert len(acts) == 10
    assert [a.shortcut().toString() for a in acts] == [f"Ctrl+{(i + 1) % 10}" for i in range(10)]
    # Sekme ipucu kısayolu gösterir
    assert "Ctrl+5" in w.tabs.tabToolTip(4)
    # Sekme değiştirip kapatınca durum kaydedilir
    w.tabs.setCurrentIndex(7)
    w.close()
    state = load_ui_state()
    assert state["tab"] == 7
    assert isinstance(state.get("geometry"), str) and state["geometry"]


def test_gamemode_health_score(qtbot, pkgmgr):
    from abrekoptimizer.core import gameopt as go
    from abrekoptimizer.ui.main_window import GameModeTab
    tab = GameModeTab()
    qtbot.addWidget(tab)
    # Sahte öneri listesiyle skor hesabı
    recs = [
        go.Recommendation("a", "b", [], "critical"),
        go.Recommendation("c", "d", [], "warn"),
        go.Recommendation("e", "f", [], "info"),
    ]
    assert tab._health_score(recs) == 100 - 15 - 5
    assert tab._health_score([]) == 100
    qtbot.waitUntil(lambda: not (tab._worker and tab._worker.isRunning()), timeout=15000)


def test_profiles_save_load_apply(tmp_path, monkeypatch, qtbot, pkgmgr):
    import abrekoptimizer.core.profiles as prof
    cfg = tmp_path / "abrek"
    monkeypatch.setattr(prof, "PROFILES_FILE", cfg / "profiles.json")
    p = prof.Profile(name="test", governor="performance", bbr=True)
    prof.save_all({"test": p})
    loaded = prof.load_all()
    assert "test" in loaded
    cmds = loaded["test"].commands()
    joined = " ".join(" ".join(c) for c in cmds)
    assert "frequency-set" in joined and "tcp_congestion_control" in joined
