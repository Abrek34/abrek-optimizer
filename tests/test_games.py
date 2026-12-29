"""Oyun Profilleri: çekirdek (kütüphane, launch, tweaks, cache) ve sekme testleri."""
from __future__ import annotations

import pytest

from abrekoptimizer.core import gameopt as go
from abrekoptimizer.core.games import cache, launch, library, tweaks
from abrekoptimizer.core.games.models import LaunchConfig


def _status(**overrides) -> go.Status:
    st = go.Status()
    for key, value in overrides.items():
        setattr(st, key, value)
    return st


# ---------------------------------------------------------------------------
# Kütüphane bütünlüğü
# ---------------------------------------------------------------------------

def test_library_integrity():
    games = library.all_games()
    assert len(games) == 10
    assert len({g.id for g in games}) == len(games)
    assert len({g.steam_appid for g in games}) == len(games)
    for g in games:
        assert g.mode in ("native", "proton", "either"), g.id
        assert g.name and g.summary and g.accent.startswith("#"), g.id
        assert g.tags and g.graphics and g.tips and g.sources, g.id
        assert g.tweak_ids, g.id
        for tid in g.tweak_ids:
            assert tid in tweaks.TWEAKS, (g.id, tid)
        for title, url in g.sources:
            assert title and url.startswith("https://"), (g.id, url)
        # Önerilen launch options her zaman geçerli ve tek %command% içerir
        assert g.launch_options.count("%command%") == 1, g.id
        assert launch.validate_launch(g.launch_options) == [], g.id
        # Hazır reçeteler de geçerli olmalı
        for preset in g.launch_presets:
            assert preset.label and preset.description and preset.options, g.id
            assert launch.validate_launch(preset.options) == [], (g.id, preset.label)


def test_library_lookup_and_search():
    cs2 = library.by_id("cs2")
    assert cs2 is not None and cs2.steam_appid == 730 and cs2.mode == "native"
    assert library.by_appid(990080).id == "hogwarts-legacy"
    assert library.by_id("yok-boyle-oyun") is None
    assert library.by_appid(1) is None
    assert [g.id for g in library.search("hogwarts")] == ["hogwarts-legacy"]
    assert [g.id for g in library.search("730")] == ["cs2"]
    assert library.search("") == list(library.all_games())
    assert library.search("  ") == list(library.all_games())
    # Türkçe büyük/küçük harf duyarsız etiket araması
    assert library.by_id("cs2") in library.search("REKABETÇİ")
    assert library.search("zzzz-olmayan-sey") == []


def test_hogwarts_extra_cache_paths():
    hw = library.by_id("hogwarts-legacy")
    assert hw.cache_extra
    rel, pattern = hw.cache_extra[0]
    assert rel.format(appid=hw.steam_appid).endswith("ProgramData/Hogwarts Legacy")
    assert pattern == "*.ushaderprecache"


# ---------------------------------------------------------------------------
# Başlatma seçenekleri
# ---------------------------------------------------------------------------

def test_launch_builder_order_quoting_and_gamescope():
    cfg = LaunchConfig(
        env=(("LD_PRELOAD", ""), ("SDL_VIDEODRIVER", "wayland")),
        wrappers=("mangohud", "gamescope", "gamemoderun"),
        game_args=("+fps_max", "0", "-name", "a b"),
        gamescope_args=("-f", "-W", "2560", "-H", "1440"),
    )
    text = launch.build_launch_options(cfg)
    assert text == (
        'LD_PRELOAD="" SDL_VIDEODRIVER=wayland gamemoderun '
        "gamescope -f -W 2560 -H 1440 --mangoapp -- %command% "
        '+fps_max 0 -name "a b"'
    )
    assert launch.validate_launch(text) == []


def test_launch_without_gamescope_keeps_mangohud_wrapper():
    text = launch.build_launch_options(
        LaunchConfig(wrappers=("mangohud", "gamemoderun"), game_args=("-novid",))
    )
    assert text == "gamemoderun mangohud %command% -novid"


def test_launch_builder_rejects_invalid_input():
    with pytest.raises(ValueError):
        launch.build_launch_options(LaunchConfig(wrappers=("bilinmeyen",)))
    with pytest.raises(ValueError):
        launch.build_launch_options(LaunchConfig(env=(("1BAD", "x"),)))
    with pytest.raises(ValueError):
        launch.build_launch_options(LaunchConfig(game_args=("a\nb",)))
    with pytest.raises(ValueError):
        launch.build_launch_options(LaunchConfig(wrappers=("gamescope",), gamescope_args=("-f\n",)))
    with pytest.raises(ValueError):
        launch.build_launch_options(LaunchConfig(env=(("KEY", "a\nb"),)))


def test_validate_launch_issues():
    assert launch.validate_launch("") != []
    assert launch.validate_launch("gamemoderun %command%") == []
    assert launch.validate_launch("gamemoderun") != []  # %command% eksik
    assert launch.validate_launch("%command% %command%") != []
    assert launch.validate_launch("bilinmeyen-arac %command%") != []
    assert launch.validate_launch("KEY=1 gamemoderun %command%") == []
    assert launch.validate_launch("KEY=\"a b\" %command%") == []
    assert launch.validate_launch('echo "%command%"') != []  # dengesiz tırnak
    # Kabuk boru hattı içeren gelişmiş reçete (Elden Ring çevrimdışı) kabul edilir
    pipe = (
        'PROTON_ENABLE_WAYLAND=1 gamemoderun echo "%command%" | '
        "sed 's/start_protected_game.exe/eldenring.exe/' | sh"
    )
    assert launch.validate_launch(pipe) == []


def test_normalize_wrappers():
    assert launch.normalize_wrappers(["gamescope", "prime-run", "yok", "mangohud"]) == (
        "prime-run", "mangohud", "gamescope",
    )


# ---------------------------------------------------------------------------
# Tweak durum mantığı
# ---------------------------------------------------------------------------

def test_cpu_governor_and_epp_states():
    gov = tweaks.TWEAKS["cpu_performance"]
    assert gov.state(_status(cpu_governor="powersave")) == tweaks.STATE_NEEDED
    assert gov.state(_status(cpu_governor="performance")) == tweaks.STATE_OK
    assert gov.state(_status(cpu_governor="")) == tweaks.STATE_NA

    epp = tweaks.TWEAKS["epp_performance"]
    amd = _status(cpu_driver="amd-pstate-epp", epp="balance_power")
    assert epp.state(amd) == tweaks.STATE_NEEDED
    amd.epp = "performance"
    assert epp.state(amd) == tweaks.STATE_OK
    intel = _status(cpu_driver="intel_pstate", epp="performance")
    assert epp.state(intel) == tweaks.STATE_NA


def test_bbr_states():
    bbr = tweaks.TWEAKS["bbr"]
    assert bbr.state(_status(tcp_cc="cubic", tcp_qdisc="fq_codel")) == tweaks.STATE_NEEDED
    assert bbr.state(_status(tcp_cc="bbr", tcp_qdisc="fq")) == tweaks.STATE_OK
    assert bbr.state(_status(tcp_cc="bbr3", tcp_qdisc="fq")) == tweaks.STATE_OK
    assert bbr.state(_status(tcp_cc="bbr", tcp_qdisc="fq_codel")) == tweaks.STATE_NEEDED
    assert bbr.state(_status(tcp_cc="", tcp_qdisc="")) == tweaks.STATE_MANUAL


def test_swappiness_depends_on_zram():
    sw = tweaks.TWEAKS["swappiness"]
    zram = _status(zram_active=True, swappiness=60)
    assert sw.state(zram) == tweaks.STATE_NEEDED
    assert sw.commands(zram) == [go.cmd_set_swappiness(180, persist=True)]
    zram.swappiness = 150
    assert sw.state(zram) == tweaks.STATE_OK

    disk = _status(zram_active=False, swappiness=60)
    assert sw.state(disk) == tweaks.STATE_NEEDED
    assert sw.commands(disk) == [go.cmd_set_swappiness(10, persist=True)]
    disk.swappiness = 10
    assert sw.state(disk) == tweaks.STATE_OK


def test_thp_and_vm_max_map_count():
    thp = tweaks.TWEAKS["thp_madvise"]
    assert thp.state(_status(thp="always")) == tweaks.STATE_NEEDED
    assert thp.state(_status(thp="madvise")) == tweaks.STATE_OK
    assert thp.state(_status(thp="")) == tweaks.STATE_NA

    mmc = tweaks.TWEAKS["max_map_count"]
    assert mmc.state(_status(vm_max_map_count=65530)) == tweaks.STATE_NEEDED
    assert mmc.state(_status(vm_max_map_count=1048576)) == tweaks.STATE_OK
    assert mmc.state(_status(vm_max_map_count=0)) == tweaks.STATE_MANUAL


def test_kwin_tearing_tweak_states_and_commands():
    kw = tweaks.TWEAKS["kwin_tearing"]
    base = dict(desktop_env="KDE", compositor="wayland")
    st = _status(**base)
    assert kw.state(st) == tweaks.STATE_NEEDED
    cmds = kw.commands(st)
    assert len(cmds) == 2  # tearing + latency policy

    st2 = _status(**base, kwin_allow_tearing=True, kwin_latency_policy="Low")
    assert kw.state(st2) == tweaks.STATE_NEEDED
    # tearing zaten açık olsa da politika düzeltilir → iki komut
    assert kw.commands(st2) == [go.cmd_kwin_allow_tearing(True), go.cmd_kwin_latency_policy("ExtremelyLow")]

    st3 = _status(**base, kwin_allow_tearing=True, kwin_latency_policy="ExtremelyLow")
    assert kw.state(st3) == tweaks.STATE_OK

    assert kw.state(_status(desktop_env="GNOME", compositor="wayland")) == tweaks.STATE_NA
    assert kw.state(_status(desktop_env="KDE", compositor="x11")) == tweaks.STATE_NA


def test_ananicy_conflict_and_scx():
    an = tweaks.TWEAKS["ananicy_conflict"]
    st = _status(has_ananicy_cpp=True, has_gamemode=True, ananicy_service="active")
    assert an.state(st) == tweaks.STATE_NEEDED
    st.ananicy_service = "inactive"
    assert an.state(st) == tweaks.STATE_OK
    assert an.state(_status(has_ananicy_cpp=False)) == tweaks.STATE_NA

    scx = tweaks.TWEAKS["scx_bpfland"]
    assert scx.state(_status(has_scx_loader=False, scx_running="")) == tweaks.STATE_NA
    assert scx.state(_status(has_scx_loader=True, scx_running="scx_lavd")) == tweaks.STATE_NEEDED
    assert scx.state(_status(has_scx_loader=True, scx_running="scx_bpfland")) == tweaks.STATE_OK
    # sysfs sürüm ekli ad döndürebilir: bpfland_1.1.4_x86_64_unknown_linux_gnu → bpfland
    assert scx.state(_status(has_scx_loader=True, scx_running="bpfland_1.1.4_x86_64_unknown_linux_gnu")) == tweaks.STATE_OK
    assert scx.state(_status(has_scx_loader=True, scx_running="rusty_1.0.0_x86_64")) == tweaks.STATE_NEEDED


def test_shader_cache_env_tweak(tmp_path, monkeypatch):
    monkeypatch.setenv("XDG_CONFIG_HOME", str(tmp_path))
    tw = tweaks.TWEAKS["shader_cache_size"]
    st = _status(gpu_vendor="AMD")
    assert tw.state(st) == tweaks.STATE_NEEDED
    assert not cache.has_shader_cache_env("AMD")

    env_dir = tmp_path / "environment.d"
    env_dir.mkdir()
    (env_dir / "abrek-gaming.conf").write_text("MESA_SHADER_CACHE_MAX_SIZE=12G\n")
    assert tw.state(st) == tweaks.STATE_OK
    # NVIDIA farklı anahtar arar
    assert tw.state(_status(gpu_vendor="NVIDIA")) == tweaks.STATE_NEEDED
    assert tw.state(_status(gpu_vendor="")) == tweaks.STATE_NA


def test_manual_tweaks_are_reported_as_manual():
    st = _status(gpu_vendor="NVIDIA", desktop_env="KDE", compositor="x11")
    assert tweaks.TWEAKS["nvidia_max_perf"].state(st) == tweaks.STATE_MANUAL
    assert tweaks.TWEAKS["amd_gpu_perf"].state(st) == tweaks.STATE_NA


def test_tweaks_for_game_filters_inapplicable():
    hw = library.by_id("hogwarts-legacy")
    intel = _status(cpu_driver="intel_pstate", epp="performance", gpu_vendor="Intel")
    ids = [t.id for t in tweaks.tweaks_for_game(hw, intel)]
    assert "epp_performance" not in ids
    assert "nvidia_max_perf" not in ids
    assert "max_map_count" in ids
    assert "epp_performance" in [t.id for t in tweaks.tweaks_for_game(hw)]


def test_summarize_and_apply_plan_only_include_needed():
    st = _status(
        cpu_governor="powersave", tcp_cc="bbr", tcp_qdisc="fq",
        vm_max_map_count=1048576, swappiness=10, zram_active=False,
    )
    selected = [tweaks.TWEAKS["cpu_performance"], tweaks.TWEAKS["bbr"], tweaks.TWEAKS["swappiness"]]
    assert tweaks.summarize(selected, st) == (2, 1, 0)

    cmds, descs, applied = tweaks.apply_plan(selected, st)
    assert [t.id for t in applied] == ["cpu_performance"]
    assert len(cmds) == 1 and len(descs) == 1
    assert cmds[0] == go.cmd_set_governor("performance")


# ---------------------------------------------------------------------------
# Steam kütüphanesi ve shader önbelleği
# ---------------------------------------------------------------------------

def _make_steam(tmp_path):
    root = tmp_path / "Steam"
    root2 = tmp_path / "SteamLibrary"
    (root / "steamapps").mkdir(parents=True)
    (root2 / "steamapps").mkdir(parents=True)
    (root / "steamapps" / "libraryfolders.vdf").write_text(
        f'"libraryfolders"\n{{\n\t"0"\n\t{{\n\t\t"path"\t\t"{root.as_posix()}"\n\t}}\n'
        f'\t"1"\n\t{{\n\t\t"path"\t\t"{root2.as_posix()}"\n\t}}\n}}\n'
    )
    (root / "steamapps" / "appmanifest_990080.acf").write_text('"AppState" { "appid" "990080" }')
    (root2 / "steamapps" / "appmanifest_730.acf").write_text('"AppState" { "appid" "730" }')
    return root, root2


def test_steam_libraries_and_installed_apps(tmp_path):
    root, root2 = _make_steam(tmp_path)
    assert cache.parse_library_folders(root / "steamapps" / "libraryfolders.vdf") == [root, root2]
    libs = cache.steam_libraries([root])
    assert libs == [root, root2]
    installed = cache.installed_apps(libs)
    assert set(installed) == {990080, 730}
    assert installed[730] == root2
    assert cache.is_installed(990080, libs) and not cache.is_installed(570, libs)
    assert cache.steam_run_url(730) == "steam://rungameid/730"
    assert cache.parse_library_folders(tmp_path / "yok.vdf") == []


def test_shader_cache_files_size_and_clean(tmp_path):
    root, _root2 = _make_steam(tmp_path)
    hw = library.by_id("hogwarts-legacy")

    base = root / "steamapps" / "shadercache" / "990080"
    (base / "sub").mkdir(parents=True)
    (base / "a.bin").write_bytes(b"x" * 100)
    (base / "sub" / "b.bin").write_bytes(b"y" * 50)

    hw_dir = root / "steamapps" / "compatdata" / "990080" / "pfx" / "drive_c" / "ProgramData" / "Hogwarts Legacy"
    hw_dir.mkdir(parents=True)
    (hw_dir / "one.ushaderprecache").write_bytes(b"z" * 30)
    (hw_dir / "ignore.txt").write_bytes(b"n" * 10)
    extra_dir = hw_dir / "nested"
    extra_dir.mkdir()
    (extra_dir / "two.ushaderprecache").write_bytes(b"w" * 20)

    libs = [root]
    files = cache.shader_cache_files(hw, libs)
    names = sorted(f.name for f in files)
    assert names == ["a.bin", "b.bin", "one.ushaderprecache", "two.ushaderprecache"]
    assert cache.shader_cache_size(hw, libs) == 200

    freed, errors = cache.clean_shader_cache(hw, libs)
    assert errors == []
    assert freed == 200
    assert cache.shader_cache_files(hw, libs) == []
    assert cache.shader_cache_size(hw, libs) == 0
    # Klasörlere dokunulmaz, eşleşmeyen dosya kalır
    assert base.is_dir() and extra_dir.is_dir() and (hw_dir / "ignore.txt").is_file()
    assert not any(hw_dir.glob("*.ushaderprecache"))


def test_shader_cache_env_helpers(tmp_path, monkeypatch):
    monkeypatch.setenv("XDG_CONFIG_HOME", str(tmp_path))
    assert cache.shader_env_file() == tmp_path / "environment.d" / "abrek-gaming.conf"
    assert cache.shader_env_lines("AMD") == ["MESA_SHADER_CACHE_MAX_SIZE=12G"]
    assert cache.shader_env_lines("Intel") == ["MESA_SHADER_CACHE_MAX_SIZE=12G"]
    nv = cache.shader_env_lines("NVIDIA")
    assert any("__GL_SHADER_DISK_CACHE_SIZE=" in line for line in nv)
    assert any("__GL_SHADER_DISK_CACHE_SKIP_CLEANUP=1" in line for line in nv)

    cmd = cache.cmd_shader_cache_env("AMD")
    assert cmd[:2] == ["bash", "-lc"]
    assert "MESA_SHADER_CACHE_MAX_SIZE=12G" in cmd[2]
    assert "environment.d" in cmd[2] and "abrek-gaming.conf" in cmd[2]
    assert "__GL_SHADER_DISK_CACHE_SIZE=12000000000" in cache.cmd_shader_cache_env("NVIDIA")[2]

    assert cache.has_shader_cache_env("AMD") is False
    env_dir = tmp_path / "environment.d"
    env_dir.mkdir()
    (env_dir / "abrek-gaming.conf").write_text("MESA_SHADER_CACHE_MAX_SIZE=12G\n")
    assert cache.has_shader_cache_env("AMD") is True
    assert cache.has_shader_cache_env("NVIDIA") is False


# ---------------------------------------------------------------------------
# Tema + Oyun Profilleri sekmesi
# ---------------------------------------------------------------------------

def test_theme_apply_is_idempotent(qtbot):
    from PySide6.QtWidgets import QApplication

    from abrekoptimizer.ui import theme

    app = QApplication.instance()
    assert app is not None
    theme.apply_theme(app)
    qss = theme.build_stylesheet()
    assert "QTabWidget#subTabs" in qss
    assert "QPushButton[accent=\"true\"]" in qss
    # ikinci çağrı hata vermemeli ve aynı stil sayfasını korumalı
    theme.apply_theme(app)
    assert app.styleSheet() == qss
    lbl = theme.pill_label("x", theme.SUCCESS, theme.PANEL)
    assert lbl.property("pill") is True
    theme.set_prop(lbl, "tone", "ok")


def test_games_tab_builder_selection_and_filters(qtbot):
    from PySide6.QtWidgets import QApplication

    from abrekoptimizer.ui import theme
    from abrekoptimizer.ui.games_tab import GamesTab

    theme.apply_theme(QApplication.instance())
    tab = GamesTab()
    qtbot.addWidget(tab)
    qtbot.waitUntil(lambda: tab._status is not None or bool(tab._status_error), timeout=20000)
    qtbot.waitUntil(lambda: not (tab._worker and tab._worker.isRunning()), timeout=20000)

    # Varsayılan seçim ilk oyun (CS2) ve oluşturucu önerilenle birebir aynı
    cs2 = library.by_id("cs2")
    assert tab._current_game is not None and tab._current_game.id == "cs2"
    assert tab._builder_result is not None
    assert tab._builder_result.text() == cs2.launch_options

    # Başka oyuna geçiş: builder yeniden kurulur
    tab.games_list.setCurrentItem(tab._items["hogwarts-legacy"])
    assert tab._current_game.id == "hogwarts-legacy"
    hw = library.by_id("hogwarts-legacy")
    assert tab._builder_result.text() == hw.launch_options
    assert tab.preset_combo.count() == 1 + len(hw.launch_presets)
    assert tab.graphics_table is not None and tab.graphics_table.rowCount() == len(hw.graphics)

    # Hazır reçete seçimi preset metnini gösterir
    tab.preset_combo.setCurrentIndex(1)
    assert tab.preset_line.text() == hw.launch_presets[0].options
    tab.preset_combo.setCurrentIndex(0)

    # Toggle sarmalayıcılar → sonuç değişir
    tab._builder_wrappers["mangohud"].setChecked(True)
    assert "mangohud" in tab._builder_result.text()
    tab._builder_wrappers["gamescope"].setChecked(True)
    assert "gamescope" in tab._builder_result.text() and "--mangoapp" in tab._builder_result.text()
    tab._reset_builder(hw)
    assert tab._builder_result.text() == hw.launch_options

    # Donanım kademesi filtresi: 'all' tüm satırlar, 'mid' ortak + mid satırlar
    all_rows = tab.graphics_table.rowCount()
    tab.tier_combo.setCurrentIndex(tab.tier_combo.findData("mid"))
    mid_rows = tab.graphics_table.rowCount()
    assert 0 < mid_rows <= all_rows

    # Arama filtresi
    tab.search_edit.setText("hogwarts")
    visible = [g.id for g in tab._games if not tab._items[g.id].isHidden()]
    assert visible == ["hogwarts-legacy"]
    tab.search_edit.setText("eşleşmeyen-sorgu-xyz")
    assert tab._current_game is None
    tab.search_edit.setText("")
    assert tab._current_game is not None

    # Ekran dışı / durum yazısı bir tweak grubu üretmiş olmalı
    assert tab._status is not None or tab._status_error
