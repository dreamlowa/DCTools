"""Иконки Lucide для Qt-интерфейса (ISC).

SVG лежат в ui/assets/lucide; при отрисовке цвет подставляется вместо
`currentColor`, поэтому иконки следуют теме. Лицензия и авторство —
ui/assets/lucide/LICENSE.
"""
from __future__ import annotations

from functools import lru_cache
from pathlib import Path

from PySide6.QtCore import QByteArray, QRectF, QSize, Qt
from PySide6.QtGui import QIcon, QPainter, QPixmap
from PySide6.QtSvg import QSvgRenderer

ICONS = Path(__file__).resolve().parent / "assets" / "lucide"
SIZE = 64
DEFAULT_COLOR = "#7b8494"

ALIASES = {
    "gear": "settings",
    "settings": "settings",
    "search": "search",
    "printer": "printer",
    "image": "image",
    "folder": "folder",
    "folder-open": "folder-open",
    "doc": "file-text",
    "check": "check",
    "bars": "chart-column",
    "reset": "rotate-ccw",
    "refresh": "refresh-cw",
    "help": "circle-question-mark",
    "save": "save",
    "load": "download",
    "trash": "trash",
    "files": "files",
    "merge": "files",
    "download": "download",
    "upload": "upload",
    "sun": "sun",
    "moon": "moon",
    "play": "play",
    "stop": "square",
    "table": "table",
    "excel": "file-spreadsheet",
    "plug": "plug",
    "power": "power",
    "cross": "x",
    "grid": "grid-2x2",
    "erase": "eraser",
    "code": "code",
    "scan": "scan-line",
    "list": "list",
    "plus": "plus",
    "chevron": "chevron-down",
    "barcode": "barcode",
    "tag": "tag",
    "zap": "zap",
    "convert": "arrow-left-right",
    "journal": "scroll-text",
    "dot": "circle-dot",
}


@lru_cache(maxsize=512)
def _render(name: str, color: str) -> QPixmap:
    file_name = ALIASES.get(name, name)
    path = ICONS / f"{file_name}.svg"
    pixmap = QPixmap(SIZE, SIZE)
    pixmap.fill(Qt.GlobalColor.transparent)
    if not path.is_file():
        return pixmap
    try:
        text = path.read_text(encoding="utf-8")
    except OSError:
        return pixmap
    text = text.replace('stroke="currentColor"', f'stroke="{color}"')
    text = text.replace('fill="currentColor"', f'fill="{color}"')
    renderer = QSvgRenderer(QByteArray(text.encode("utf-8")))
    if not renderer.isValid():
        return pixmap
    painter = QPainter(pixmap)
    try:
        # Qt ставит иконку чуть выше центра текста — компенсируем сдвигом,
        # но глиф рисуем в КВАДРАТ, чтобы не растягивать по ширине.
        side = int(SIZE * 0.76)
        top = SIZE - side
        left = (SIZE - side) // 2
        renderer.render(painter, QRectF(left, top, side, side))
    finally:
        painter.end()
    return pixmap


def icon(name: str, color: str = DEFAULT_COLOR) -> QIcon:
    return QIcon(_render(name, color))


def has_icon(name: str) -> bool:
    return (ICONS / f"{ALIASES.get(name, name)}.svg").is_file()

def attach(button, name: str, size: int = 16) -> None:
    """Поставить иконку кнопке и запомнить её имя для перекраски под тему.

    Qt рисует подпись вплотную к иконке, поэтому добавляем тонкий пробел
    перед текстом — зазор становится заметным.
    """
    button.setProperty("iconName", name)
    button.setIconSize(QSize(size, size))
    button.setIcon(icon(name))
    text = button.text()
    if text and not text.startswith("\u2009"):
        button.setText("\u2009" + text)


def retint(widget, color: str) -> None:
    """Перекрасить иконку виджета, если она была поставлена через attach()."""
    name = widget.property("iconName")
    if isinstance(name, str) and name:
        widget.setIcon(icon(name, color))
