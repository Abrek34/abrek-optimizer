"""Ctrl+K global hızlı arama penceresi."""
from __future__ import annotations

from collections.abc import Callable
from dataclasses import dataclass

from PySide6.QtCore import QEvent, Qt
from PySide6.QtWidgets import (
    QDialog,
    QLabel,
    QLineEdit,
    QListWidget,
    QListWidgetItem,
    QVBoxLayout,
)

from abrekoptimizer.i18n import tr as _

_TR_FOLD = str.maketrans({
    "ı": "i", "İ": "i", "I": "i", "i": "i",
    "ş": "s", "Ş": "s", "ğ": "g", "Ğ": "g",
    "ü": "u", "Ü": "u", "ö": "o", "Ö": "o",
    "ç": "c", "Ç": "c",
})


def fold_text(text: str) -> str:
    """Türkçe karakterleri sadeleştirip küçük harfe çevirir (arama için)."""
    return (text or "").translate(_TR_FOLD).casefold().strip()


@dataclass
class SearchEntry:
    title: str
    subtitle: str = ""
    category: str = ""
    keywords: str = ""
    action: Callable[[], None] | None = None

    def haystack(self) -> str:
        return fold_text(" ".join((self.title, self.subtitle, self.category, self.keywords)))


class QuickSearchDialog(QDialog):
    """Sekmeler, oyunlar, alt sayfalar ve komutlar arasında hızlı geçiş."""

    def __init__(self, parent, entries: list[SearchEntry]):
        super().__init__(parent)
        self.setWindowTitle(_("Hızlı Ara"))
        self.resize(580, 430)
        self.setModal(True)
        self._entries = list(entries)
        self._filtered: list[SearchEntry] = []

        lay = QVBoxLayout(self)
        lay.setContentsMargins(12, 12, 12, 10)
        lay.setSpacing(8)
        self.search_edit = QLineEdit()
        self.search_edit.setPlaceholderText(_("Sekme, oyun veya komut ara... (yazmaya başlayın)"))
        self.search_edit.setClearButtonEnabled(True)
        self.search_edit.textChanged.connect(self.refresh)
        self.search_edit.returnPressed.connect(self.activate_current)
        self.search_edit.installEventFilter(self)
        lay.addWidget(self.search_edit)
        self.list = QListWidget()
        self.list.setUniformItemSizes(False)
        self.list.itemActivated.connect(lambda _item: self.activate_current())
        self.list.itemClicked.connect(self._on_item_clicked)
        lay.addWidget(self.list, 1)
        hint = QLabel(_("↑↓ seç · Enter aç · Esc kapat"))
        hint.setProperty("role", "caption")
        lay.addWidget(hint)
        self.refresh("")
        self.search_edit.setFocus()

    def eventFilter(self, obj, event):
        if obj is self.search_edit and event.type() == QEvent.KeyPress:
            key = event.key()
            if key in (Qt.Key_Down, Qt.Key_Up) and self.list.count():
                row = self.list.currentRow()
                delta = 1 if key == Qt.Key_Down else -1
                self.list.setCurrentRow(max(0, min(self.list.count() - 1, row + delta)))
                return True
        return super().eventFilter(obj, event)

    def filtered_entries(self, query: str) -> list[SearchEntry]:
        tokens = [t for t in fold_text(query).split() if t]
        if not tokens:
            # boş sorguda tüm girişler: kategorilere göre orijinal sıra
            return list(self._entries)

        def score(e: SearchEntry) -> int:
            title = fold_text(e.title)
            sub = fold_text(f"{e.subtitle} {e.category} {e.keywords}")
            hay = e.haystack()
            if not all(t in hay for t in tokens):
                return -1
            s = 0
            if all(t in title for t in tokens):
                s += 20
            if title.startswith(tokens[0]):
                s += 15
            for t in tokens:
                if title.startswith(t):
                    s += 6
                elif t in title:
                    s += 3
                elif t in sub:
                    s += 1
            return s

        ranked = [(score(e), i, e) for i, e in enumerate(self._entries)]
        kept = [x for x in ranked if x[0] >= 0]
        kept.sort(key=lambda x: (-x[0], x[1]))
        return [e for _s, _i, e in kept]

    def refresh(self, query: str | None = None) -> None:
        if query is None:
            query = self.search_edit.text()
        self._filtered = self.filtered_entries(query)
        self.list.clear()
        if not self._filtered:
            item = QListWidgetItem(_("Sonuç bulunamadı"))
            item.setFlags(Qt.NoItemFlags)
            self.list.addItem(item)
            return
        for e in self._filtered:
            label = e.title
            if e.subtitle:
                label += f"  —  {e.subtitle}"
            if e.category:
                label = f"[{e.category}]  {label}"
            item = QListWidgetItem(label)
            self.list.addItem(item)
        self.list.setCurrentRow(0)

    def _on_item_clicked(self, _item) -> None:
        # tek tık yalnızca seçer; çift tık/Enter açar
        pass

    def select_index(self, index: int) -> None:
        if 0 <= index < self.list.count():
            self.list.setCurrentRow(index)

    def activate_current(self) -> None:
        if not self._filtered:
            return
        row = self.list.currentRow()
        if row < 0 or row >= len(self._filtered):
            row = 0
        self.activate_entry(self._filtered[row])

    def activate_entry(self, entry: SearchEntry) -> None:
        self.accept()
        if entry.action is not None:
            entry.action()
