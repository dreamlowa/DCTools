"""Иконки Lucide для Qt-интерфейса (ISC).

SVG лежат в ui/assets/lucide; при отрисовке цвет подставляется вместо
`currentColor`, поэтому иконки следуют теме. Лицензия и авторство —
ui/assets/lucide/LICENSE.
"""
from __future__ import annotations

from functools import lru_cache
from pathlib import Path

from PySide6.QtCore import QByteArray, Qt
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
        renderer.render(painter)
    finally:
        painter.end()
    return pixmap


def icon(name: str, color: str = DEFAULT_COLOR) -> QIcon:
    return QIcon(_render(name, color))


def has_icon(name: str) -> bool:
    return (ICONS / f"{ALIASES.get(name, name)}.svg").is_file()
