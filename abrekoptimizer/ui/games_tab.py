"""Oyun Profilleri sekmesi — oyun başına başlatma seçenekleri, tweak'ler, grafik ayarları."""
from __future__ import annotations

import contextlib
import html
import shlex

from PySide6.QtCore import QSize, Qt, QTimer, QUrl
from PySide6.QtGui import QDesktopServices
from PySide6.QtWidgets import (
    QAbstractItemView,
    QApplication,
    QCheckBox,
    QComboBox,
    QFrame,
    QGridLayout,
    QGroupBox,
    QHBoxLayout,
    QHeaderView,
    QLabel,
    QLineEdit,
    QListWidget,
    QListWidgetItem,
    QMessageBox,
    QPushButton,
    QScrollArea,
    QSizePolicy,
    QSplitter,
    QTableWidget,
    QTableWidgetItem,
    QVBoxLayout,
    QWidget,
)

from abrekoptimizer.core import cleaner as cl
from abrekoptimizer.core import gameopt as go
from abrekoptimizer.core import history
from abrekoptimizer.core.games import cache, launch, library, tweaks
from abrekoptimizer.core.games.models import TIER_LABELS, GameProfile, LaunchConfig
from abrekoptimizer.i18n import tr as _
from abrekoptimizer.ui import theme
from abrekoptimizer.ui.game_tab import GameStatusWorker
from abrekoptimizer.ui.plan_dialog import PlanDialog
from abrekoptimizer.ui.runtime import Step, run_steps

# Genel amaçlı ortam değişkeni seçenekleri: (anahtar, varsayılan değer)
ENV_OPTIONS: tuple[tuple[str, str], ...] = (
    ("PROTON_ENABLE_WAYLAND", "1"),
    ("SDL_VIDEODRIVER", "wayland"),
    ("LD_PRELOAD", ""),
)

WRAPPER_LABELS: dict[str, str] = {
    "prime-run": "prime-run (NVIDIA hibrit)",
    "game-performance": "game-performance (CachyOS)",
    "gamemoderun": "GameMode (gamemoderun)",
    "mangohud": "MangoHud (FPS paneli)",
    "gamescope": "Gamescope (mikro-compositor)",
}


class GamesTab(QWidget):
    """Küratörlü oyun profilleri sekmesi."""

    _GRAPHICS_ROW_H = 34

    def __init__(self):
        super().__init__()
        self._games: tuple[GameProfile, ...] = library.all_games()
        self._status: go.Status | None = None
        self._status_error: str = ""
        self._worker: GameStatusWorker | None = None
        self._installed: dict[int, object] = {}
        self._current_game: GameProfile | None = None
        self._items: dict[str, QListWidgetItem] = {}
        self._item_subs: dict[str, tuple[QLabel, bool]] = {}

        # Detay paneli widget referansları (yeniden kurulurken güncellenir)
        self._builder_game: GameProfile | None = None
        self.preset_combo: QComboBox | None = None
        self.preset_line: QLineEdit | None = None
        self.preset_desc: QLabel | None = None
        self.tier_combo: QComboBox | None = None
        self.graphics_table: QTableWidget | None = None
        self._builder_env_checks: dict[str, QCheckBox] = {}
        self._builder_env_values: dict[str, str] = {}
        self._builder_wrappers: dict[str, QCheckBox] = {}
        self._builder_abrek_chk: QCheckBox | None = None
        self._builder_args: QLineEdit | None = None
        self._builder_gamescope_args: QLineEdit | None = None
        self._builder_result: QLineEdit | None = None
        self._builder_warn: QLabel | None = None

        outer = QVBoxLayout(self)
        outer.setContentsMargins(10, 10, 10, 10)
        outer.setSpacing(8)
        outer.addLayout(self._build_topbar())

        splitter = QSplitter(Qt.Horizontal)
        splitter.setChildrenCollapsible(False)

        self.games_list = QListWidget()
        self.games_list.setMinimumWidth(250)
        self.games_list.setMaximumWidth(340)
        self.games_list.currentItemChanged.connect(self._on_selection_changed)
        splitter.addWidget(self.games_list)

        self.detail_scroll = QScrollArea()
        self.detail_scroll.setWidgetResizable(True)
        self.detail_scroll.setHorizontalScrollBarPolicy(Qt.ScrollBarAlwaysOff)
        self.detail_container = QWidget()
        self.detail_layout = QVBoxLayout(self.detail_container)
        self.detail_layout.setContentsMargins(4, 2, 10, 10)
        self.detail_layout.setSpacing(10)
        self.detail_scroll.setWidget(self.detail_container)
        splitter.addWidget(self.detail_scroll)
        splitter.setStretchFactor(1, 1)
        splitter.setSizes([275, 760])
        outer.addWidget(splitter, 1)

        self._scan_installed()
        self._populate_list()
        self.reload_status()

    # ------------------------------------------------------------------ üst bar
    def _build_topbar(self) -> QHBoxLayout:
        row = QHBoxLayout()
        row.setSpacing(8)
        title = QLabel(_("Oyun Profilleri"))
        title.setProperty("role", "h2")
        row.addWidget(title)
        sub = QLabel(_("Steam oyunlarınız için hazır performans profilleri"))
        sub.setProperty("role", "caption")
        row.addWidget(sub)
        row.addStretch(1)

        self.search_edit = QLineEdit()
        self.search_edit.setPlaceholderText(_("Oyun ara... (ad, tür, AppID)"))
        self.search_edit.setClearButtonEnabled(True)
        self.search_edit.setFixedWidth(230)
        self.search_edit.textChanged.connect(self._apply_filter)
        row.addWidget(self.search_edit)

        self.filter_combo = QComboBox()
        self.filter_combo.addItem(_("Tümü"), "all")
        self.filter_combo.addItem(_("Kurulu oyunlar"), "installed")
        self.filter_combo.addItem(_("Yerel Linux"), "native")
        self.filter_combo.addItem(_("Proton"), "proton")
        self.filter_combo.currentIndexChanged.connect(self._apply_filter)
        row.addWidget(self.filter_combo)

        self.refresh_lib_btn = QPushButton(_("Kütüphaneyi yenile"))
        self.refresh_lib_btn.setToolTip(
            _("Steam kütüphanesini (kurulu oyunlar, shader önbellekleri) ve sistem durumunu yeniden tarar")
        )
        self.refresh_lib_btn.clicked.connect(self.refresh_all)
        row.addWidget(self.refresh_lib_btn)
        return row

    # ------------------------------------------------------------- liste / filtre
    def _scan_installed(self) -> None:
        try:
            self._installed = cache.installed_apps()
        except Exception:
            self._installed = {}

    def _mode_pill(self, game: GameProfile) -> QLabel:
        color = theme.SUCCESS if game.mode == "native" else theme.INFO if game.mode == "proton" else theme.VIOLET
        return self._pill(_(game.mode_label), color)

    @staticmethod
    def _pill(text: str, color: str) -> QLabel:
        return theme.pill_label(
            text, color, theme.mix(color, theme.PANEL, 0.82), theme.mix(color, theme.PANEL, 0.5)
        )

    def _populate_list(self) -> None:
        current_id = self._current_game.id if self._current_game else None
        self.games_list.blockSignals(True)
        self.games_list.clear()
        self._items.clear()
        self._item_subs.clear()
        for g in self._games:
            item = QListWidgetItem()
            item.setData(Qt.UserRole, g.id)
            item.setSizeHint(QSize(0, 56))
            self.games_list.addItem(item)

            w = QWidget()
            w.setAttribute(Qt.WA_TranslucentBackground, True)
            w.setStyleSheet("background: transparent;")
            lay = QHBoxLayout(w)
            lay.setContentsMargins(9, 6, 8, 6)
            lay.setSpacing(9)
            dot = QLabel()
            dot.setPixmap(theme.dot_icon(g.accent, 12).pixmap(12, 12))
            dot.setFixedSize(14, 14)
            dot.setStyleSheet("background: transparent;")
            lay.addWidget(dot, 0, Qt.AlignTop)

            col = QVBoxLayout()
            col.setContentsMargins(0, 0, 0, 0)
            col.setSpacing(1)
            name = QLabel(g.name)
            name.setStyleSheet("font-weight: 600; background: transparent;")
            installed = g.steam_appid in self._installed
            sub_parts = [_(g.mode_label), f"AppID {g.steam_appid}"]
            if installed:
                sub_parts.append(_("Kurulu"))
            sub = QLabel(" · ".join(sub_parts))
            sub.setStyleSheet(
                f"color: {theme.SUCCESS if installed else theme.TEXT_MUTED};"
                " font-size: 11px; background: transparent;"
            )
            col.addWidget(name)
            col.addWidget(sub)
            lay.addLayout(col, 1)

            self.games_list.setItemWidget(item, w)
            self._items[g.id] = item
            self._item_subs[g.id] = (sub, installed)
        self.games_list.blockSignals(False)

        self._apply_filter()
        if current_id and current_id in self._items and not self._items[current_id].isHidden():
            item = self._items[current_id]
            if self.games_list.currentItem() is not item:
                self.games_list.setCurrentItem(item)
            else:
                self._on_selection_changed(item)
        else:
            self._select_first()

    def _apply_filter(self) -> None:
        if not hasattr(self, "search_edit"):
            return
        text = self.search_edit.text().strip()
        mode = self.filter_combo.currentData()
        matches = {g.id for g in library.search(text)}
        visible: list[str] = []
        for g in self._games:
            item = self._items.get(g.id)
            if item is None:
                continue
            ok = g.id in matches
            if ok and mode == "installed":
                ok = g.steam_appid in self._installed
            elif ok and mode == "native":
                ok = g.mode in ("native", "either")
            elif ok and mode == "proton":
                ok = g.mode in ("proton", "either")
            item.setHidden(not ok)
            if ok:
                visible.append(g.id)

        cur = self.games_list.currentItem()
        cur_id = cur.data(Qt.UserRole) if cur is not None else None
        if cur_id not in visible or self._current_game is None:
            if visible:
                first = self._items[visible[0]]
                if self.games_list.currentItem() is first:
                    self._on_selection_changed(first)
                else:
                    self.games_list.setCurrentItem(first)
            else:
                self._current_game = None
                self._clear_detail(_("Eşleşen oyun yok. Arama veya filtreyi değiştirin."))

    def _select_first(self) -> None:
        for g in self._games:
            item = self._items.get(g.id)
            if item is not None and not item.isHidden():
                if self.games_list.currentItem() is not item:
                    self.games_list.setCurrentItem(item)
                else:
                    self._on_selection_changed(item)
                return
        self._current_game = None
        self._clear_detail(_("Gösterilecek oyun yok."))

    def select_game(self, game_id: str) -> bool:
        """Kimliğe göre oyunu seçer (global arama / dış çağrılar için)."""
        item = self._items.get(game_id)
        if item is None:
            return False
        if item.isHidden():
            self.search_edit.blockSignals(True)
            self.search_edit.clear()
            self.search_edit.blockSignals(False)
            self.filter_combo.blockSignals(True)
            self.filter_combo.setCurrentIndex(0)
            self.filter_combo.blockSignals(False)
            self._apply_filter()
            item = self._items.get(game_id)
            if item is None:
                return False
        self.games_list.setCurrentItem(item)
        self.games_list.scrollToItem(item)
        self._on_selection_changed(item)
        return True

    def _on_selection_changed(self, current: QListWidgetItem | None, _previous=None) -> None:
        if current is None:
            return
        g = library.by_id(current.data(Qt.UserRole))
        if g is None:
            return
        self._refresh_list_colors()
        self._current_game = g
        self._build_detail(g)

    def _refresh_list_colors(self) -> None:
        """Seçili satırın alt yazısını mavi zemin üzerinde okunur yapar."""
        cur = self.games_list.currentItem()
        cur_id = cur.data(Qt.UserRole) if cur is not None else None
        for gid, (sub, installed) in self._item_subs.items():
            color = (
                "#eaf4fd" if gid == cur_id
                else theme.SUCCESS if installed else theme.TEXT_MUTED
            )
            sub.setStyleSheet(f"color: {color}; font-size: 11px; background: transparent;")

    # --------------------------------------------------------------- durum okuma
    def reload_status(self) -> None:
        if self._worker and self._worker.isRunning():
            return
        self.refresh_lib_btn.setEnabled(False)
        self._worker = GameStatusWorker()
        self._worker.done.connect(self._on_status)
        self._worker.failed.connect(self._on_status_failed)
        self._worker.start()

    def refresh_all(self) -> None:
        go.clear_status_cache()
        self._scan_installed()
        self._populate_list()
        self.reload_status()

    def _on_status(self, st) -> None:
        if self.sender() is not self._worker:
            return
        self.refresh_lib_btn.setEnabled(True)
        self._status = st
        self._status_error = ""
        self._scan_installed()
        self._populate_list()

    def _on_status_failed(self, msg: str) -> None:
        if self.sender() is not self._worker:
            return
        self.refresh_lib_btn.setEnabled(True)
        self._status_error = msg
        if self._current_game is not None:
            self._build_detail(self._current_game)

    # -------------------------------------------------------------- detay paneli
    def _clear_detail(self, message: str = "") -> None:
        while self.detail_layout.count():
            item = self.detail_layout.takeAt(0)
            w = item.widget()
            if w is not None:
                # deleteLater() bir sonraki olay döngüsü turuna kadar bekler; hemen gizle ki
                # oyun değiştirirken eski detay bir an bile görünmesin.
                w.hide()
                w.deleteLater()
        self.preset_combo = None
        self.preset_line = None
        self.preset_desc = None
        self.tier_combo = None
        self.graphics_table = None
        self._builder_env_checks = {}
        self._builder_env_values = {}
        self._builder_wrappers = {}
        self._builder_abrek_chk = None
        self._builder_args = None
        self._builder_gamescope_args = None
        self._builder_result = None
        self._builder_warn = None
        if message:
            lbl = QLabel(message)
            lbl.setWordWrap(True)
            lbl.setProperty("role", "muted")
            lbl.setAlignment(Qt.AlignCenter)
            self.detail_layout.addStretch(1)
            self.detail_layout.addWidget(lbl)
            self.detail_layout.addStretch(1)

    def _build_detail(self, game: GameProfile) -> None:
        self._clear_detail()
        self._builder_game = game
        lay = self.detail_layout
        lay.addWidget(self._build_header_card(game))
        lay.addWidget(self._build_launch_group(game))
        lay.addWidget(self._build_tweaks_group(game))
        lay.addWidget(self._build_graphics_group(game))
        if game.tips:
            lay.addWidget(self._build_bullets_group(_("İpuçları"), game.tips))
        if game.known_issues or game.proton_notes:
            lay.addWidget(self._build_issues_group(game))
        if game.sources:
            lay.addWidget(self._build_sources_group(game))
        lay.addStretch(1)

    def _build_header_card(self, game: GameProfile) -> QFrame:
        card = QFrame()
        theme.make_card(card)
        lay = QVBoxLayout(card)
        lay.setContentsMargins(16, 14, 16, 14)
        lay.setSpacing(9)

        head = QHBoxLayout()
        head.setSpacing(11)
        bar = QFrame()
        bar.setFixedSize(5, 40)
        bar.setStyleSheet(f"background: {game.accent}; border: none; border-radius: 2px;")
        head.addWidget(bar)

        col = QVBoxLayout()
        col.setSpacing(4)
        name = QLabel(game.name)
        name.setProperty("role", "h1")
        col.addWidget(name)
        pills = QHBoxLayout()
        pills.setSpacing(6)
        pills.addWidget(self._mode_pill(game))
        if game.steam_appid in self._installed:
            pills.addWidget(self._pill(_("Kurulu"), theme.SUCCESS))
        else:
            pills.addWidget(theme.pill_label(_("Kurulu değil"), theme.TEXT_MUTED, theme.PANEL_ALT, theme.BORDER))
        pills.addWidget(theme.pill_label(f"Steam AppID {game.steam_appid}", theme.TEXT_SOFT, theme.PANEL_ALT, theme.BORDER))
        for tag in game.tags:
            pills.addWidget(theme.pill_label(tag, theme.TEXT_MUTED, "transparent", theme.BORDER))
        pills.addStretch(1)
        col.addLayout(pills)
        head.addLayout(col, 1)
        lay.addLayout(head)

        summary = QLabel(game.summary)
        summary.setWordWrap(True)
        summary.setStyleSheet(f"color: {theme.TEXT_SOFT};")
        lay.addWidget(summary)

        # Eylem satırı: Steam'de başlat + shader önbelleği
        actions = QHBoxLayout()
        actions.setSpacing(8)
        play_btn = QPushButton(_("Steam'de başlat"))
        theme.accent_button(play_btn)
        play_btn.setToolTip(cache.steam_run_url(game.steam_appid))
        play_btn.clicked.connect(lambda: self._launch_game(game))
        actions.addWidget(play_btn)

        try:
            cache_bytes = cache.shader_cache_size(game)
        except Exception:
            cache_bytes = 0
        clean_btn = QPushButton(_("Shader önbelleğini temizle"))
        theme.danger_button(clean_btn)
        clean_btn.setEnabled(cache_bytes > 0)
        clean_btn.clicked.connect(lambda: self._clean_shader_cache(game))
        actions.addWidget(clean_btn)
        cache_lbl = QLabel(
            _("Shader önbelleği: {size}").format(size=cl.human_size(cache_bytes))
            if cache_bytes > 0
            else _("Shader önbelleği bulunamadı")
        )
        cache_lbl.setProperty("role", "caption")
        actions.addWidget(cache_lbl)
        actions.addStretch(1)
        lay.addLayout(actions)
        return card

    # ------------------------------------------------------- başlatma seçenekleri
    def _env_label(self, key: str, value: str) -> str:
        if key == "PROTON_ENABLE_WAYLAND":
            return _("PROTON_ENABLE_WAYLAND=1 — Proton Wayland sürücüsü")
        if key == "SDL_VIDEODRIVER":
            return _("SDL_VIDEODRIVER=wayland — Yerel Wayland")
        if key == "LD_PRELOAD":
            return _('LD_PRELOAD="" — Steam overlay kapalı')
        shown = value if value else '""'
        return f"{key}={shown}"

    def _env_tooltip(self, key: str) -> str:
        if key == "PROTON_ENABLE_WAYLAND":
            return _("Proton oyunlarını Wayland üzerinden çalıştırır (deneysel, genelde daha akıcı). Sorun olursa kapatın.")
        if key == "SDL_VIDEODRIVER":
            return _("Yerel Linux oyunlarında SDL'yi Wayland sürücüsüne zorlar.")
        if key == "LD_PRELOAD":
            return _("Steam/Discord overlay kancasını kaldırır. Overlay çalışmaz ama bazı sistemlerde stutter azalır.")
        return key

    def _build_launch_group(self, game: GameProfile) -> QGroupBox:
        grp = QGroupBox(_("Başlatma Seçenekleri"))
        v = QVBoxLayout(grp)
        v.setSpacing(8)

        hint = QLabel(
            _("Steam → oyun → Özellikler → Başlatma Seçenekleri alanına yapıştırın. "
              "%command% tam olarak bir kez bulunmalı.")
        )
        hint.setWordWrap(True)
        hint.setProperty("role", "caption")
        v.addWidget(hint)

        # --- Hazır reçeteler
        preset_row = QHBoxLayout()
        preset_row.setSpacing(8)
        preset_row.addWidget(QLabel(_("Hazır reçete:")))
        self.preset_combo = QComboBox()
        self.preset_combo.addItem(_("Önerilen (varsayılan)"), -1)
        for i, p in enumerate(game.launch_presets):
            self.preset_combo.addItem(p.label, i)
        self.preset_combo.setSizePolicy(QSizePolicy.Expanding, QSizePolicy.Fixed)
        self.preset_combo.currentIndexChanged.connect(self._on_preset_changed)
        preset_row.addWidget(self.preset_combo, 1)
        v.addLayout(preset_row)

        self.preset_desc = QLabel()
        self.preset_desc.setWordWrap(True)
        self.preset_desc.setProperty("role", "caption")
        v.addWidget(self.preset_desc)

        line_row = QHBoxLayout()
        line_row.setSpacing(6)
        self.preset_line = QLineEdit()
        self.preset_line.setReadOnly(True)
        self.preset_line.setStyleSheet("font-family: monospace;")
        line_row.addWidget(self.preset_line, 1)
        copy_btn = QPushButton(_("Kopyala"))
        theme.accent_button(copy_btn)
        copy_btn.clicked.connect(lambda: self._copy_text(self.preset_line.text(), copy_btn))
        line_row.addWidget(copy_btn)
        v.addLayout(line_row)

        sep = QFrame()
        sep.setFixedHeight(1)
        sep.setStyleSheet(f"background: {theme.BORDER_SOFT}; border: none;")
        v.addWidget(sep)

        # --- Kendi seçeneklerini oluştur
        b_title = QLabel(_("Kendi seçeneklerini oluştur"))
        b_title.setProperty("role", "accent")
        v.addWidget(b_title)

        env_grid = QGridLayout()
        env_grid.setHorizontalSpacing(14)
        env_grid.setVerticalSpacing(4)
        default_env = dict(game.launch.env)
        keys: list[str] = []
        for k, _val in (*ENV_OPTIONS, *game.launch.env):
            if k not in keys:
                keys.append(k)
        generic_values = dict(ENV_OPTIONS)
        self._builder_env_checks = {}
        self._builder_env_values = {}
        for idx, key in enumerate(keys):
            val = default_env.get(key, generic_values.get(key, "1"))
            cb = QCheckBox(self._env_label(key, val))
            cb.setChecked(key in default_env and default_env[key] == val)
            cb.setToolTip(self._env_tooltip(key))
            cb.toggled.connect(self._update_builder)
            env_grid.addWidget(cb, idx // 2, idx % 2)
            self._builder_env_checks[key] = cb
            self._builder_env_values[key] = val
        v.addLayout(env_grid)

        w_grid = QGridLayout()
        w_grid.setHorizontalSpacing(14)
        w_grid.setVerticalSpacing(4)
        self._builder_wrappers = {}
        for idx, (wkey, wlabel) in enumerate(WRAPPER_LABELS.items()):
            cb = QCheckBox(wlabel)
            cb.setChecked(wkey in game.launch.wrappers)
            cb.setToolTip(
                _("Sarmalayıcılar %command% öncesine kanonik sırayla eklenir.")
            )
            cb.toggled.connect(self._update_builder)
            w_grid.addWidget(cb, idx // 3, idx % 3)
            self._builder_wrappers[wkey] = cb
        self._builder_abrek_chk = QCheckBox(
            _("Abrek Optimizer sarmalayıcısı — oyun açılırken profili/tweak'leri uygula, çıkışta geri al")
        )
        self._builder_abrek_chk.setChecked(game.launch.abrek_wrap)
        self._builder_abrek_chk.setToolTip(
            _("Başlatma seçeneklerine 'abrek-optimizer --game {appid}' ekler. Oyun başlarken "
              "sistem ayarları oturumluk uygulanır, oyun kapanınca eski haline döner.").format(
                  appid=game.steam_appid)
        )
        self._builder_abrek_chk.toggled.connect(self._update_builder)
        w_grid.addWidget(self._builder_abrek_chk, len(WRAPPER_LABELS) // 3 + 1, 0, 1, 3)
        v.addLayout(w_grid)

        args_row = QHBoxLayout()
        args_row.setSpacing(8)
        args_row.addWidget(QLabel(_("Oyun argümanları:")))
        self._builder_args = QLineEdit(" ".join(shlex.quote(a) for a in game.launch.game_args))
        self._builder_args.setPlaceholderText("ör. -novid -console +fps_max 0")
        self._builder_args.setStyleSheet("font-family: monospace;")
        self._builder_args.textChanged.connect(self._update_builder)
        args_row.addWidget(self._builder_args, 1)
        args_row.addWidget(QLabel(_("Gamescope argümanları:")))
        self._builder_gamescope_args = QLineEdit(" ".join(game.launch.gamescope_args))
        self._builder_gamescope_args.setStyleSheet("font-family: monospace;")
        self._builder_gamescope_args.setFixedWidth(130)
        self._builder_gamescope_args.setToolTip(_("Yalnızca Gamescope işaretliyken kullanılır (ör. -f, -W 2560 -H 1440)"))
        self._builder_gamescope_args.textChanged.connect(self._update_builder)
        args_row.addWidget(self._builder_gamescope_args)
        v.addLayout(args_row)

        result_row = QHBoxLayout()
        result_row.setSpacing(6)
        result_row.addWidget(QLabel(_("Sonuç:")))
        self._builder_result = QLineEdit()
        self._builder_result.setReadOnly(True)
        self._builder_result.setStyleSheet("font-family: monospace;")
        result_row.addWidget(self._builder_result, 1)
        copy_b = QPushButton(_("Kopyala"))
        copy_b.clicked.connect(lambda: self._copy_text(self._builder_result.text(), copy_b))
        result_row.addWidget(copy_b)
        reset_b = QPushButton(_("Sıfırla"))
        theme.quiet_button(reset_b)
        reset_b.clicked.connect(lambda: self._reset_builder(game))
        result_row.addWidget(reset_b)
        v.addLayout(result_row)

        self._builder_warn = QLabel()
        self._builder_warn.setWordWrap(True)
        self._builder_warn.setStyleSheet(f"color: {theme.DANGER};")
        self._builder_warn.setVisible(False)
        v.addWidget(self._builder_warn)

        self._on_preset_changed(0)
        self._update_builder()
        return grp

    def _on_preset_changed(self, _index: int = 0) -> None:
        game = self._current_game
        if game is None or self.preset_combo is None or self.preset_line is None:
            return
        i = self.preset_combo.currentData()
        if i is None or i < 0:
            self.preset_line.setText(game.launch_options)
            if self.preset_desc is not None:
                self.preset_desc.setText(
                    _("Bu oyun için önerilen varsayılan: moda ve yaygın donanıma göre seçilmiş sarmalayıcılar.")
                )
        else:
            preset = game.launch_presets[i]
            self.preset_line.setText(preset.options)
            if self.preset_desc is not None:
                self.preset_desc.setText(preset.description)
        self.preset_line.setCursorPosition(0)

    def _reset_builder(self, game: GameProfile) -> None:
        default_env = dict(game.launch.env)
        generic_values = dict(ENV_OPTIONS)
        for key, cb in self._builder_env_checks.items():
            val = default_env.get(key, generic_values.get(key, "1"))
            self._builder_env_values[key] = val
            cb.blockSignals(True)
            cb.setChecked(key in default_env and default_env[key] == val)
            cb.blockSignals(False)
        for key, cb in self._builder_wrappers.items():
            cb.blockSignals(True)
            cb.setChecked(key in game.launch.wrappers)
            cb.blockSignals(False)
        if self._builder_abrek_chk is not None:
            self._builder_abrek_chk.blockSignals(True)
            self._builder_abrek_chk.setChecked(game.launch.abrek_wrap)
            self._builder_abrek_chk.blockSignals(False)
        if self._builder_args is not None:
            self._builder_args.blockSignals(True)
            self._builder_args.setText(" ".join(shlex.quote(a) for a in game.launch.game_args))
            self._builder_args.blockSignals(False)
        if self._builder_gamescope_args is not None:
            self._builder_gamescope_args.blockSignals(True)
            self._builder_gamescope_args.setText(" ".join(game.launch.gamescope_args))
            self._builder_gamescope_args.blockSignals(False)
        self._update_builder()

    def _update_builder(self) -> None:
        if self._current_game is None or self._builder_result is None:
            return
        env = tuple(
            (key, self._builder_env_values.get(key, "1"))
            for key, cb in self._builder_env_checks.items()
            if cb.isChecked()
        )
        wrappers = tuple(key for key, cb in self._builder_wrappers.items() if cb.isChecked())
        args_text = self._builder_args.text() if self._builder_args is not None else ""
        try:
            args = tuple(shlex.split(args_text))
        except ValueError:
            args = tuple(args_text.split())
        gamescope_checked = bool(
            self._builder_wrappers.get("gamescope") and self._builder_wrappers["gamescope"].isChecked()
        )
        if self._builder_gamescope_args is not None:
            self._builder_gamescope_args.setEnabled(gamescope_checked)
        gw_text = self._builder_gamescope_args.text() if self._builder_gamescope_args is not None else "-f"
        gw_args = tuple(gw_text.split()) or ("-f",)
        abrek_wrap = bool(self._builder_abrek_chk is not None and self._builder_abrek_chk.isChecked())
        try:
            text = launch.build_launch_options(
                LaunchConfig(
                    env=env, wrappers=wrappers, game_args=args,
                    gamescope_args=gw_args, abrek_wrap=abrek_wrap,
                ),
                appid=self._current_game.steam_appid,
            )
        except ValueError as e:
            self._builder_result.setText("")
            if self._builder_warn is not None:
                self._builder_warn.setText(str(e))
                self._builder_warn.setVisible(True)
            return
        issues = launch.validate_launch(text)
        self._builder_result.setText(text)
        self._builder_result.setCursorPosition(0)
        if self._builder_warn is not None:
            self._builder_warn.setText(" ".join(issues))
            self._builder_warn.setVisible(bool(issues))

    def _copy_text(self, text: str, btn: QPushButton) -> None:
        if not text:
            return
        cb = QApplication.clipboard()
        if cb is not None:
            cb.setText(text)
        original = btn.text()
        btn.setText(_("Kopyalandı ✓"))

        def _restore():
            with contextlib.suppress(RuntimeError):
                btn.setText(original)

        QTimer.singleShot(1500, _restore)

    def _launch_game(self, game: GameProfile) -> None:
        history.record("oyun_baslat", game.name)
        QDesktopServices.openUrl(QUrl(cache.steam_run_url(game.steam_appid)))

    def _clean_shader_cache(self, game: GameProfile) -> None:
        try:
            files = cache.shader_cache_files(game)
        except Exception:
            files = []
        if not files:
            QMessageBox.information(self, _("Bilgi"), _("Silinecek shader önbelleği bulunamadı."))
            return
        size = cache.shader_cache_size(game)
        reply = QMessageBox.question(
            self,
            _("Onayla"),
            _("'{name}' için {size} shader önbelleği ({n} dosya) silinecek. "
              "İlk açılışta yeniden derlenir. Devam edilsin mi?").format(
                name=game.name, size=cl.human_size(size), n=len(files)
            ),
            QMessageBox.Yes | QMessageBox.No,
            QMessageBox.No,
        )
        if reply != QMessageBox.Yes:
            return
        freed, errors = cache.clean_shader_cache(game)
        history.record("shader_cache_temizleme", f"{game.name}: {cl.human_size(freed)}")
        if errors:
            QMessageBox.warning(
                self,
                _("Kısmen tamamlandı"),
                _("{size} boşaltıldı, {n} dosya silinemedi:\n{errs}").format(
                    size=cl.human_size(freed), n=len(errors), errs="\n".join(errors[:5])
                ),
            )
        else:
            QMessageBox.information(
                self,
                _("Bilgi"),
                _("{size} shader önbelleği silindi. İlk açılışta yeniden derlenir.").format(
                    size=cl.human_size(freed)
                ),
            )
        if self._current_game is not None and self._current_game.id == game.id:
            self._build_detail(game)

    # ------------------------------------------------------------ tweak grubu
    def _tweak_row(self, tw: tweaks.Tweak, st: go.Status) -> QFrame:
        state = tw.state(st)
        row = QFrame()
        row.setStyleSheet(
            f"QFrame {{ background: {theme.BG_SOFT}; border: 1px solid {theme.BORDER_SOFT};"
            " border-radius: 8px; }"
        )
        lay = QHBoxLayout(row)
        lay.setContentsMargins(11, 8, 10, 8)
        lay.setSpacing(10)

        col = QVBoxLayout()
        col.setSpacing(2)
        title_row = QHBoxLayout()
        title_row.setSpacing(7)
        if state == tweaks.STATE_OK:
            pill = self._pill(_("✓ Tamam"), theme.SUCCESS)
            color = theme.SUCCESS
        elif state == tweaks.STATE_MANUAL:
            pill = self._pill(_("Manuel / oturumluk"), theme.INFO)
            color = theme.INFO
        else:
            color = (
                theme.DANGER if tw.severity == "critical"
                else theme.WARN if tw.severity == "warn"
                else theme.ACCENT
            )
            pill = self._pill(_("Uygulanmalı"), color)
        title_row.addWidget(pill)
        title = QLabel(f"<b>{html.escape(tw.title)}</b>")
        title.setStyleSheet(f"color: {color if state != tweaks.STATE_OK else theme.TEXT}; background: transparent;")
        title_row.addWidget(title, 1)
        col.addLayout(title_row)
        desc = QLabel(tw.description)
        desc.setWordWrap(True)
        desc.setProperty("role", "caption")
        col.addWidget(desc)
        lay.addLayout(col, 1)

        if state != tweaks.STATE_OK:
            btn = QPushButton(_("Uygula"))
            if state == tweaks.STATE_NEEDED and tw.severity == "critical":
                theme.accent_button(btn)
            btn.setSizePolicy(QSizePolicy.Fixed, QSizePolicy.Fixed)
            btn.clicked.connect(lambda _c=False, t=tw, s=st: self._apply_tweak(t, s))
            lay.addWidget(btn, 0, Qt.AlignVCenter)
        return row

    def _apply_tweak(self, tw: tweaks.Tweak, st: go.Status) -> None:
        try:
            cmds = tw.commands(st)
        except ValueError as e:
            QMessageBox.warning(self, _("Hata"), str(e))
            return
        if not cmds:
            QMessageBox.information(self, _("Bilgi"), _("Uygulanacak komut yok."))
            return
        body = _("'{title}' uygulanacak. Emin misiniz?").format(title=tw.title) + "\n\n" + tw.description
        reply = QMessageBox.question(
            self, _("Onayla"), body, QMessageBox.Yes | QMessageBox.No, QMessageBox.No
        )
        if reply != QMessageBox.Yes:
            return
        steps = [Step(label=tw.title, command=c) for c in cmds]
        title = _("Oyun tweak'i: {title}").format(title=tw.title)
        outcome = run_steps(self, title, steps, snapshot_context=title)
        if outcome.executed:
            game_name = self._current_game.name if self._current_game else ""
            history.record("oyun_tweak", f"{game_name}: {tw.title}")
            self.reload_status()

    def _apply_missing(self, game: GameProfile, applicable: list[tweaks.Tweak]) -> None:
        st = self._status
        if st is None:
            return
        cmds, descs, applied = tweaks.apply_plan(applicable, st)
        if not cmds:
            QMessageBox.information(self, _("Bilgi"), _("Uygulanacak öneri yok."))
            return
        plan = PlanDialog(self, _("Uygulama Planı"), cmds, descs)
        if not plan.exec() or not plan.accepted_plan:
            return
        listed = "\n".join(f"• {t.title}" for t in applied)
        reply = QMessageBox.warning(
            self,
            _("Onayla"),
            _("Toplam {n} ayar uygulanacak. Önce otomatik snapshot alınır; adımlar tek tek "
              "gösterilir ve ilk hatada durulur.").format(n=len(applied)) + f"\n\n{listed}",
            QMessageBox.Yes | QMessageBox.No,
            QMessageBox.No,
        )
        if reply != QMessageBox.Yes:
            return
        steps = [Step(label=desc, command=cmd) for desc, cmd in zip(descs, cmds, strict=True)]
        history.record("oyun_profil_uygulama", f"{game.name}: {len(applied)} tweak")
        title = _("Oyun profili uygulanıyor: {name}").format(name=game.name)
        outcome = run_steps(self, title, steps, snapshot_context=title)
        if outcome.executed:
            self.reload_status()

    def _build_tweaks_group(self, game: GameProfile) -> QGroupBox:
        grp = QGroupBox(_("Sistem Optimizasyonları (bu oyun için)"))
        v = QVBoxLayout(grp)
        v.setSpacing(7)

        if self._status is None:
            msg = _("Sistem durumu okunuyor...")
            if self._status_error:
                msg = _("Sistem durumu okunamadı: {err}").format(err=self._status_error)
            lbl = QLabel(msg)
            lbl.setWordWrap(True)
            lbl.setProperty("role", "muted")
            v.addWidget(lbl)
            return grp

        st = self._status
        applicable = tweaks.tweaks_for_game(game, st)
        ok, needed, manual = tweaks.summarize(applicable, st)

        head = QHBoxLayout()
        head.setSpacing(8)
        summary = QLabel(
            _("{ok} uygun · {needed} uygulanmalı · {manual} manuel").format(ok=ok, needed=needed, manual=manual)
        )
        summary.setProperty("role", "caption")
        head.addWidget(summary)
        head.addStretch(1)
        apply_btn = QPushButton(_("Eksikleri uygula ({n})").format(n=needed))
        theme.accent_button(apply_btn)
        apply_btn.setEnabled(needed > 0)
        apply_btn.setToolTip(_("Uygulanması gereken tüm tweak'leri önizleyip tek seferde çalıştırır"))
        apply_btn.clicked.connect(lambda: self._apply_missing(game, applicable))
        head.addWidget(apply_btn)
        v.addLayout(head)

        if not applicable:
            none_lbl = QLabel(_("Bu oyun için bu makinede uygulanabilir tweak yok."))
            none_lbl.setProperty("role", "muted")
            v.addWidget(none_lbl)
            return grp

        for tw in applicable:
            v.addWidget(self._tweak_row(tw, st))
        return grp

    # ----------------------------------------------------------- grafik grubu
    def _build_graphics_group(self, game: GameProfile) -> QGroupBox:
        grp = QGroupBox(_("Grafik Ayarları"))
        v = QVBoxLayout(grp)
        v.setSpacing(8)

        top = QHBoxLayout()
        top.setSpacing(8)
        top.addWidget(QLabel(_("Donanım kademesi:")))
        self.tier_combo = QComboBox()
        self.tier_combo.addItem(_("Tümü"), "all")
        for tier in ("low", "mid", "high"):
            self.tier_combo.addItem(_(TIER_LABELS[tier]), tier)
        self.tier_combo.setToolTip(
            _("VRAM kademesine göre aynı ayar için geçerli öneriyi gösterir; ortak ayarlar her zaman görünür.")
        )
        self.tier_combo.currentIndexChanged.connect(lambda _i=0: self._refresh_graphics_table(game))
        top.addWidget(self.tier_combo)
        top.addStretch(1)
        v.addLayout(top)

        table = QTableWidget(0, 4)
        table.setHorizontalHeaderLabels([_("Ayar"), _("Kademe"), _("Değer"), _("Neden")])
        table.verticalHeader().setVisible(False)
        table.setEditTriggers(QAbstractItemView.NoEditTriggers)
        table.setSelectionMode(QAbstractItemView.NoSelection)
        table.setFocusPolicy(Qt.NoFocus)
        table.setAlternatingRowColors(True)
        # Sabit satır yüksekliği: uzun "Neden" metinleri sütunda kısaltılır, tamamı tooltip'te.
        # (Word-wrap + resizeRowsToContents, tablo ilk kurulduğunda dar genişlikle ölçüp
        #  satırları devasa bırakabiliyor.)
        table.setWordWrap(False)
        table.verticalHeader().setDefaultSectionSize(self._GRAPHICS_ROW_H)
        table.setShowGrid(False)
        hdr = table.horizontalHeader()
        hdr.setSectionResizeMode(0, QHeaderView.ResizeToContents)
        hdr.setSectionResizeMode(1, QHeaderView.ResizeToContents)
        hdr.setSectionResizeMode(2, QHeaderView.ResizeToContents)
        hdr.setSectionResizeMode(3, QHeaderView.Stretch)
        hdr.setHighlightSections(False)
        table.setVerticalScrollBarPolicy(Qt.ScrollBarAsNeeded)
        table.setHorizontalScrollBarPolicy(Qt.ScrollBarAlwaysOff)
        self.graphics_table = table
        v.addWidget(table)
        self._refresh_graphics_table(game)
        return grp

    @staticmethod
    def _graphics_rows(game: GameProfile, tier: str):
        if tier == "all":
            return list(game.graphics)
        order: list[str] = []
        by_setting: dict[str, dict[str, object]] = {}
        for gs in game.graphics:
            if gs.setting not in by_setting:
                order.append(gs.setting)
                by_setting[gs.setting] = {}
            by_setting[gs.setting][gs.tier] = gs
        rows = []
        for setting in order:
            opts = by_setting[setting]
            row = opts.get(tier) or opts.get("all")
            if row is not None:
                rows.append(row)
        return rows

    def _refresh_graphics_table(self, game: GameProfile) -> None:
        table = self.graphics_table
        if table is None:
            return
        tier = self.tier_combo.currentData() if self.tier_combo is not None else "all"
        rows = self._graphics_rows(game, tier or "all")
        table.setRowCount(len(rows))
        for r, gs in enumerate(rows):
            setting_it = QTableWidgetItem(gs.setting)
            setting_it.setToolTip(gs.setting)
            tier_lbl = _(TIER_LABELS.get(gs.tier, gs.tier))
            tier_it = QTableWidgetItem(tier_lbl)
            tier_it.setForeground(Qt.GlobalColor.gray)
            tier_it.setToolTip(_("Donanım kademesi: {t}").format(t=tier_lbl))
            value_it = QTableWidgetItem(gs.value)
            font = value_it.font()
            font.setBold(True)
            value_it.setFont(font)
            why_it = QTableWidgetItem(gs.why)
            why_it.setToolTip(gs.why)
            table.setItem(r, 0, setting_it)
            table.setItem(r, 1, tier_it)
            table.setItem(r, 2, value_it)
            table.setItem(r, 3, why_it)

        header_h = max(32, table.horizontalHeader().height())
        total = header_h + len(rows) * self._GRAPHICS_ROW_H + table.frameWidth() * 2 + 4
        table.setFixedHeight(max(120, min(total, 470)))

    # ---------------------------------------------------- ipuçları / sorunlar / kaynak
    @staticmethod
    def _bullets_label(items: tuple[str, ...], color: str, prefix: str = "") -> QLabel:
        parts = [
            f"<div style='margin-bottom:5px;'>•&nbsp;&nbsp;{html.escape(prefix + item)}</div>"
            for item in items
        ]
        lbl = QLabel("".join(parts))
        lbl.setWordWrap(True)
        lbl.setTextFormat(Qt.RichText)
        lbl.setTextInteractionFlags(Qt.TextSelectableByMouse)
        lbl.setStyleSheet(f"color: {color};")
        return lbl

    @staticmethod
    def _build_bullets_group(title: str, items: tuple[str, ...]) -> QGroupBox:
        grp = QGroupBox(title)
        v = QVBoxLayout(grp)
        v.addWidget(GamesTab._bullets_label(items, theme.TEXT_SOFT))
        return grp

    def _build_issues_group(self, game: GameProfile) -> QGroupBox:
        grp = QGroupBox(_("Bilinen Sorunlar & Proton Notları"))
        v = QVBoxLayout(grp)
        v.setSpacing(7)
        if game.known_issues:
            v.addWidget(self._bullets_label(game.known_issues, theme.TEXT_SOFT, "⚠  "))
        if game.proton_notes:
            box = QFrame()
            box.setStyleSheet(
                f"QFrame {{ background: {theme.BG_SOFT}; border: 1px solid {theme.BORDER_SOFT};"
                " border-radius: 8px; }"
            )
            bl = QVBoxLayout(box)
            bl.setContentsMargins(11, 8, 11, 8)
            head = QLabel(_("Proton notu"))
            head.setProperty("role", "accent")
            bl.addWidget(head)
            note = QLabel(game.proton_notes)
            note.setWordWrap(True)
            note.setStyleSheet(f"color: {theme.TEXT_SOFT};")
            bl.addWidget(note)
            v.addWidget(box)
        return grp

    def _build_sources_group(self, game: GameProfile) -> QGroupBox:
        grp = QGroupBox(_("Kaynaklar"))
        v = QVBoxLayout(grp)
        links = []
        for title, url in game.sources:
            safe = html.escape(url, quote=True)
            links.append(
                f"<a style='color:{theme.ACCENT}; text-decoration:none;' href=\"{safe}\">"
                f"{html.escape(title)}</a>"
            )
        lbl = QLabel("&nbsp;&nbsp;·&nbsp;&nbsp;".join(links))
        lbl.setWordWrap(True)
        lbl.setTextFormat(Qt.RichText)
        lbl.setTextInteractionFlags(Qt.TextBrowserInteraction)
        lbl.setOpenExternalLinks(True)
        lbl.setStyleSheet(f"color: {theme.TEXT_MUTED};")
        v.addWidget(lbl)
        return grp
