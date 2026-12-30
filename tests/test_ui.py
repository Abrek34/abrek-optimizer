"""UI duman testleri (offscreen Qt)."""
from __future__ import annotations

import pytest

QtWidgets = pytest.importorskip("PySide6.QtWidgets")
from PySide6.QtWidgets import QTabWidget  # noqa: E402

from abrekoptimizer.core.pkgmanager import PackageManager  # noqa: E402


@pytest.fixture(scope="session")
def pkgmgr():
    return PackageManager.detect()


def test_main_window_has_eleven_tabs(qtbot, pkgmgr):
    from abrekoptimizer.ui.main_window import MainWindow
    w = MainWindow(pkgmgr)
    qtbot.addWidget(w)
    tabs = w.findChild(QTabWidget)
    assert tabs is not None
    assert tabs.count() == 11
    labels = [tabs.tabText(i) for i in range(tabs.count())]
    assert "Oyun Profilleri" in labels
    assert labels[-1] == "Doctor"
    # worker'ların bitmesini bekle (kapatırken abort olmaması için)
    w.close()
    qtbot.wait(500)


def test_main_window_remembers_tab_and_has_view_menu(qtbot, pkgmgr, tmp_path, monkeypatch):
    from abrekoptimizer import i18n
    from abrekoptimizer.ui.main_window import MainWindow, load_ui_state, save_ui_state

    monkeypatch.setattr(i18n, "CONFIG_DIR", tmp_path)
    save_ui_state({"geometry": "", "tab": 4})
    w = MainWindow(pkgmgr)
    qtbot.addWidget(w)
    assert w.tabs.currentIndex() == 4
    # Görünüm menüsü: 11 sekme, ilk 10'dan sonra ayırıcı, Doctor ve Ctrl+K hızlı arama
    view_menu = next(a.menu() for a in w.menuBar().actions() if a.text() == "Görünüm")
    acts = view_menu.actions()
    non_sep = [a for a in acts if not a.isSeparator()]
    assert len(acts) == 13
    assert len(non_sep) == 12
    assert [a.shortcut().toString() for a in non_sep[:10]] == [f"Ctrl+{(i + 1) % 10}" for i in range(10)]
    assert acts[10].isSeparator()
    assert non_sep[10].shortcut().toString() == "Ctrl+Shift+D"
    assert non_sep[10].text() == "Doctor"
    assert non_sep[11].shortcut().toString() == "Ctrl+K"
    # Sekme ipucu kısayolu gösterir
    assert "Ctrl+5" in w.tabs.tabToolTip(4)
    assert "Ctrl+Shift+D" in w.tabs.tabToolTip(10)
    # Sekme değiştirip kapatınca durum kaydedilir
    w.tabs.setCurrentIndex(7)
    w.close()
    state = load_ui_state()
    assert state["tab"] == 7
    assert isinstance(state.get("geometry"), str) and state["geometry"]


def test_quick_search_entries_and_filtering(qtbot, pkgmgr, tmp_path, monkeypatch):
    from abrekoptimizer import i18n
    from abrekoptimizer.ui.main_window import MainWindow

    monkeypatch.setattr(i18n, "CONFIG_DIR", tmp_path)
    w = MainWindow(pkgmgr)
    qtbot.addWidget(w)
    dlg = w.create_quick_search_dialog()
    qtbot.addWidget(dlg)
    assert len(dlg._entries) >= 25
    dlg.search_edit.setText("doctor")
    assert dlg.list.count() >= 1
    titles = [dlg.list.item(i).text() for i in range(dlg.list.count())]
    assert any("Doctor" in t for t in titles)
    dlg.search_edit.setText("cs2")
    assert dlg.list.count() >= 1
    assert "Counter-Strike 2" in dlg.list.item(0).text()
    dlg.search_edit.setText("olmayan-sey-xyz")
    assert not dlg._filtered
    assert dlg.list.count() == 1 and "Sonuç bulunamadı" in dlg.list.item(0).text()
    # Seçimi etkinleştirince Doctor sekmesine gidilir.
    dlg.search_edit.setText("doctor")
    dlg.activate_current()
    assert w.tabs.currentIndex() == 10
    w.close()


def test_header_search_button_and_doctor_open(qtbot, pkgmgr, tmp_path, monkeypatch):
    from abrekoptimizer import i18n
    from abrekoptimizer.ui.doctor_tab import DoctorTab
    from abrekoptimizer.ui.main_window import MainWindow

    monkeypatch.setattr(i18n, "CONFIG_DIR", tmp_path)
    w = MainWindow(pkgmgr)
    qtbot.addWidget(w)
    assert w.search_btn.text().startswith("Ara...")
    doctor = w.tabs.widget(10)
    assert isinstance(doctor, DoctorTab)
    w.tabs.setCurrentIndex(10)
    doctor.reload()
    qtbot.waitUntil(lambda: doctor.report is not None, timeout=30000)
    assert doctor.report is not None
    assert doctor.copy_btn.isEnabled()
    assert doctor.cards_layout.count() >= 1
    w.close()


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


def test_overview_health_card_details_and_navigation(qtbot, pkgmgr, tmp_path, monkeypatch):
    from PySide6.QtCore import QObject, Qt, Signal

    from abrekoptimizer import i18n
    from abrekoptimizer.core import gameopt as go
    from abrekoptimizer.ui import overview_tab as overview_mod
    from abrekoptimizer.ui.main_window import MainWindow

    monkeypatch.setattr(i18n, "CONFIG_DIR", tmp_path)
    monkeypatch.setattr(overview_mod.trend, "record_sample", lambda *a, **k: None)
    w = MainWindow(pkgmgr)
    qtbot.addWidget(w)
    overview = w.tabs.widget(0)
    game = w.tabs.widget(5)

    # Kartta gösterilecek öneriler: 1 kritik + 3 uyarı + 1 bilgi → skor 70.
    recs = [
        go.Recommendation("Kritik governor", "Kritik açıklama", [], "critical"),
        go.Recommendation("Uyarı scheduler", "Zamanlayıcı kapalı", [], "warn"),
        go.Recommendation("Uyarı THP", "THP always modu", [], "warn"),
        go.Recommendation("Uyarı BBR", "BBR jitter", [], "warn"),
        go.Recommendation("Bilgi zram", "zram kapalı", [], "info"),
    ]
    monkeypatch.setattr(go, "recommended_for_competitive_fps", lambda st: recs)

    class _DummyWorker(QObject):
        done = Signal(object)

        def isRunning(self):  # closeEvent güvenliği için
            return False

    # Gerçek durum okuması bitsin, sonra sahte worker ile deterministik render et.
    qtbot.waitUntil(lambda: not (overview._worker and overview._worker.isRunning()), timeout=15000)
    dummy = _DummyWorker()
    overview._worker = dummy
    dummy.done.connect(overview._render)
    dummy.done.emit(go.Status(kernel="6.12.0"))

    assert overview.score_bar.value() == 70
    assert "70" in overview.score_lbl.text()
    assert "1 kritik" in overview.score_lbl.text()
    assert "3 uyarı" in overview.score_lbl.text()
    assert "1 bilgi" in overview.score_lbl.text()
    details = overview.score_details.text()
    assert overview.score_details.isVisibleTo(overview)
    for text in ("Kritik governor", "Kritik açıklama", "Uyarı scheduler", "Zamanlayıcı kapalı",
                 "Uyarı THP", "THP always modu", "Uyarı BBR", "BBR jitter"):
        assert text in details
    # Bilgi önerisi kartta satır olarak listelenmez; ipucunda açıklamasıyla yer alır.
    tip = overview.score_card.toolTip()
    for text in ("Kritik governor", "Kritik açıklama", "Uyarı THP", "Bilgi zram", "zram kapalı"):
        assert text in tip
    assert "Bilgi zram" not in details

    # Kartta 4'ten fazla öneri varsa "+N öneri daha…" özeti çıkar.
    many = [go.Recommendation(f"Uyarı {i}", f"Sebep {i}", [], "warn") for i in range(6)]
    many_html = overview._details_html([], many)
    assert "+2 öneri daha…" in many_html
    assert "Uyarı 5" not in many_html
    assert overview._details_html([], []) == ""
    assert "Kritik veya uyarı yok" in overview._counts_html(0, 0, 0)

    # Başlık/açıklamadaki HTML karakterleri kaçışlanır.
    esc_html = overview._details_html([], [go.Recommendation("A<b>", "x & <script>", [], "warn")])
    assert "A&lt;b&gt;" in esc_html and "x &amp; &lt;script&gt;" in esc_html
    assert "<script>" not in esc_html

    # Kart tıklanınca Oyun Modu → Öneriler alt sekmesine gidilir.
    game.subtabs.setCurrentIndex(2)
    w.tabs.setCurrentIndex(0)
    qtbot.mouseClick(overview.score_card, Qt.MouseButton.LeftButton)
    assert w.tabs.currentIndex() == 5
    assert game.subtabs.currentIndex() == 0

    # "Önerileri gör →" bağlantısı da aynı yere götürür.
    game.subtabs.setCurrentIndex(4)
    w.tabs.setCurrentIndex(0)
    qtbot.mouseClick(overview.score_link, Qt.MouseButton.LeftButton)
    assert w.tabs.currentIndex() == 5
    assert game.subtabs.currentIndex() == 0

    w.close()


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
