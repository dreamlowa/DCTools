"""Иконки действий интерфейса (Bootstrap Icons через пакет tkinter-icons).

Единый реестр «ключ действия → имя иконки» и кеш готовых картинок.
Пакет необязателен: без него icon_photo() возвращает None, и кнопки
остаются текстовыми — интерфейс не падает.
"""
from __future__ import annotations

try:  # pragma: no cover - зависит от установленных пакетов
    from tkinter_icons import BootstrapIcon
except Exception:
    BootstrapIcon = None

# Ключ действия → имя иконки Bootstrap (имена проверены по glyphmap.json).
ACTION_ICONS: dict[str, str] = {
    # файлы и папки
    "select_pdf": "file-earmark-pdf",
    "select_folder": "folder2-open",
    "select_file": "file-earmark-arrow-up",
    "open_folder": "folder2-open",
    "open_code": "file-earmark-code",
    "open_pdf": "file-earmark-pdf",
    "template_save": "save",
    "template_load": "file-earmark-arrow-up",
    "excel": "file-earmark-spreadsheet",
    "csv": "file-earmark-arrow-down",
    "png": "file-earmark-image",
    # конвертация
    "convert": "play-fill",
    "stop": "stop-fill",
    "converter": "arrow-left-right",
    # этикетки DataMatrix
    "dm_generate": "file-earmark-pdf",
    "dm_print": "printer",
    "dm_preview": "arrows-angle-expand",
    "dm_check": "clipboard-check",
    "dm_report": "file-earmark-bar-graph",
    "dm_plain": "file-earmark-text",
    "dm_clear": "eraser",
    "quick_check": "check2-circle",
    # сканер и журнал
    "scanner_clear": "trash3",
    "journal_clear": "trash3",
    # этикетка
    "label_print": "printer",
    "label_pdf": "file-earmark-pdf",
    "label_window": "window",
    # справка и сервис
    "update": "cloud-arrow-down",
    "about": "info-circle",
    "feedback": "bug",
    "help": "question-circle",
    "send": "send",
    "refresh": "arrow-clockwise",
    "close": "x-lg",
}

# Пункты навигации (рельс).
NAV_ICONS: dict[str, str] = {
    "PDF → CSV": "filetype-pdf",
    "Этикетки DataMatrix": "qr-code",
    "Быстрый DataMatrix": "lightning-charge",
    "Сканер": "upc-scan",
    "Конвертер": "arrow-left-right",
    "Этикетка": "tag",
    "Журнал": "journal-text",
}

_cache: dict[tuple[str, int, str], object] = {}


def icon_photo(name: str, size: int = 16, color: str = "#1a1a1a"):
    """Возвращает tk.PhotoImage готовой иконки или None.

    Картинка рендерится из шрифта в двойном размере и уменьшается с
    LANCZOS — так контуры остаются гладкими на экране. Результат кешируется
    по (имя, размер, цвет); вызывать только после создания Tk-корня.
    """
    if BootstrapIcon is None or not name:
        return None
    key = (name, size, color)
    if key in _cache:
        return _cache[key]
    photo = None
    try:
        from PIL import Image, ImageTk

        glyph = BootstrapIcon(name, size=size * 2).to_pil().convert("RGBA")
        glyph = glyph.resize((size, size), Image.LANCZOS)
        solid = Image.new("RGBA", glyph.size, color)
        solid.putalpha(glyph.getchannel("A"))
        photo = ImageTk.PhotoImage(solid)
    except Exception:
        photo = None
    _cache[key] = photo
    return photo


def action_icon(key: str) -> str | None:
    """Имя иконки по ключу действия (None, если ключ неизвестен)."""
    return ACTION_ICONS.get(key)


def nav_icon(name: str) -> str | None:
    """Имя иконки для пункта навигации."""
    return NAV_ICONS.get(name)
