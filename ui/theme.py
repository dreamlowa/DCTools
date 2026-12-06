"""Тема оформления для Qt-интерфейса: палитра и таблица стилей.

Палитра темы «PyDracula» повторяет цвета проекта PyDracula (MIT, автор
Wanderson M. Pimenta): графит #282c34/#21252b, акцент #bd93f9, действие
#ff79c6. Взяты только значения цветов и приёмы оформления — код QSS написан
заново под наши имена объектов.
"""
from __future__ import annotations

import tempfile
from dataclasses import dataclass
from pathlib import Path

ASSETS = Path(__file__).resolve().parent / "assets"

# Резервные SVG: если папку assets не упаковали в EXE, значки всё равно
# нарисуются — файлы будут созданы во временной папке при первом запуске.
FALLBACK_SVG = {
    "check.svg": (
        '<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" '
        'viewBox="0 0 14 14"><path d="M3 7.2 L5.8 10 L11 4.2" fill="none" '
        'stroke="#ffffff" stroke-width="2" stroke-linecap="round" '
        'stroke-linejoin="round"/></svg>'
    ),
    "chevron-down.svg": (
        '<svg xmlns="http://www.w3.org/2000/svg" width="12" height="12" '
        'viewBox="0 0 12 12"><path d="M2.5 4.5 L6 8 L9.5 4.5" fill="none" '
        'stroke="#6b7280" stroke-width="1.6" stroke-linecap="round" '
        'stroke-linejoin="round"/></svg>'
    ),
    "spin-up.svg": (
        '<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10" '
        'viewBox="0 0 10 10"><path d="M2 6.5 L5 3.5 L8 6.5" fill="none" '
        'stroke="#6b7280" stroke-width="1.6" stroke-linecap="round" '
        'stroke-linejoin="round"/></svg>'
    ),
    "spin-down.svg": (
        '<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10" '
        'viewBox="0 0 10 10"><path d="M2 3.5 L5 6.5 L8 3.5" fill="none" '
        'stroke="#6b7280" stroke-width="1.6" stroke-linecap="round" '
        'stroke-linejoin="round"/></svg>'
    ),
}


def _icon_url(name: str) -> str:
    """Путь к SVG: сначала рядом с пакетом, иначе — резервная копия в temp."""
    path = ASSETS / name
    if path.is_file():
        return path.as_posix()
    svg = FALLBACK_SVG.get(name)
    if svg is None:
        return ""
    try:
        folder = Path(tempfile.gettempdir()) / "dctools-assets"
        folder.mkdir(parents=True, exist_ok=True)
        target = folder / name
        if not target.is_file():
            target.write_text(svg, encoding="utf-8")
        return target.as_posix()
    except OSError:
        return ""


@dataclass(frozen=True)
class Palette:
    bg: str
    card: str
    card_alt: str
    border: str
    text: str
    muted: str
    accent: str
    accent_hover: str
    accent_text: str
    success: str
    warn: str
    danger: str
    field: str
    selected: str


LIGHT = Palette(
    bg="#eceff6",
    card="#ffffff",
    card_alt="#f6f8fc",
    border="#dfe4ee",
    text="#11151d",
    muted="#6f7889",
    accent="#2563eb",
    accent_hover="#1d4fd8",
    accent_text="#ffffff",
    success="#12805a",
    warn="#a8730a",
    danger="#c93a3a",
    field="#ffffff",
    selected="#eef3ff",
)

DARK = Palette(
    bg="#0f1115",
    card="#171a20",
    card_alt="#1c2027",
    border="#262b33",
    text="#eef1f6",
    muted="#8790a1",
    accent="#3b82f6",
    accent_hover="#5b9bff",
    accent_text="#ffffff",
    success="#3ecf8e",
    warn="#e0b341",
    danger="#f0736f",
    field="#12151a",
    selected="#1a2434",
)


GRAPHITE = Palette(
    bg="#101113",
    card="#181a1d",
    card_alt="#1d2024",
    border="#26292e",
    text="#f1f2f4",
    muted="#8b9099",
    accent="#e8ebef",
    accent_hover="#ffffff",
    accent_text="#15171a",
    success="#5fd39b",
    warn="#d9b45c",
    danger="#e9797b",
    field="#141518",
    selected="#23262b",
)

AURORA = Palette(
    bg="#0b0e16",
    card="#141927",
    card_alt="#1a2030",
    border="#2a3247",
    text="#f0f2f8",
    muted="#8791a8",
    accent="#7c83ff",
    accent_hover="#9aa0ff",
    accent_text="#ffffff",
    success="#4fe0a6",
    warn="#f0c469",
    danger="#ff7a8a",
    field="#10141f",
    selected="#1e2540",
)

THEMES = {
    "sapphire": DARK,
    "sapphire-light": LIGHT,
    "graphite": GRAPHITE,
    "aurora": AURORA,
}
THEME_LABELS = {
    "sapphire": "Sapphire",
    "sapphire-light": "Sapphire Light",
    "graphite": "Graphite",
    "aurora": "Aurora",
}
THEME_ORDER = ("sapphire", "sapphire-light", "graphite", "aurora")
THEME_ALIASES = {"dark": "sapphire", "light": "sapphire-light",
                 "dracula": "sapphire"}


def _tinted_svg(name: str, color: str) -> str:
    """SVG-копия нужного цвета: Qt не умеет красить картинки из QSS."""
    svg = FALLBACK_SVG.get(name, "")
    source = ASSETS / name
    if source.is_file():
        try:
            svg = source.read_text(encoding="utf-8")
        except OSError:
            pass
    if not svg:
        return ""
    colored = svg.replace('stroke="#6b7280"', f'stroke="{color}"')
    colored = colored.replace('stroke="#8a94a6"', f'stroke="{color}"')
    try:
        folder = Path(tempfile.gettempdir()) / "dctools-assets"
        folder.mkdir(parents=True, exist_ok=True)
        tag = color.lstrip("#")
        target = folder / f"{name[:-4]}-{tag}.svg"
        if not target.is_file() or target.read_text(encoding="utf-8") != colored:
            target.write_text(colored, encoding="utf-8")
        return target.as_posix()
    except OSError:
        return _icon_url(name)


def palette(theme: str | bool) -> Palette:
    if isinstance(theme, bool):
        return DARK if theme else LIGHT
    return THEMES.get(THEME_ALIASES.get(theme, theme), DARK)


def stylesheet(theme: str | bool) -> str:
    name = "sapphire" if theme is True else "sapphire-light" if theme is False else theme
    p = palette(name)
    check_path = _icon_url("check.svg")
    chevron = _tinted_svg("chevron-down.svg", p.muted)
    spin_up = _tinted_svg("spin-up.svg", p.muted)
    spin_down = _tinted_svg("spin-down.svg", p.muted)
    base = f"""
    QWidget {{
        background: {p.bg};
        color: {p.text};
        font-family: "Segoe UI Variable Text", "Segoe UI", sans-serif;
        font-size: 10pt;
    }}
    QMainWindow, QScrollArea, QScrollArea > QWidget > QWidget {{
        background: {p.bg};
    }}
    QFrame#Card, QGroupBox {{
        background: {p.card};
        border: 1px solid {p.border};
        border-radius: 14px;
    }}
    QGroupBox {{
        margin-top: 0px;
        padding: 26px 14px 12px 14px;
        font-weight: 600;
    }}
    QGroupBox::title {{
        subcontrol-origin: padding;
        left: 12px;
        top: 5px;
        padding: 3px 12px;
        color: {p.text};
        font-weight: 600;
        background: {p.card_alt};
        border: 1px solid {p.border};
        border-radius: 9px;
    }}
    QLabel {{
        background: transparent;
    }}
    QLabel#Muted {{
        color: {p.muted};
    }}
    QLineEdit, QComboBox, QSpinBox, QPlainTextEdit, QTextEdit {{
        background: {p.field};
        border: 1px solid {p.border};
        border-radius: 8px;
        padding: 6px 9px;
        selection-background-color: {p.accent};
        selection-color: {p.accent_text};
    }}
    QLineEdit:focus, QComboBox:focus, QSpinBox:focus {{
        border: 1px solid {p.accent};
    }}
    QLineEdit[error="true"] {{
        border: 1px solid {p.danger};
    }}
    QComboBox QLineEdit {{
        background: transparent;
        border: none;
        padding: 0 0 0 1px;
    }}
    QCheckBox {{
        background: transparent;
        spacing: 7px;
    }}
    QCheckBox::indicator {{
        width: 15px;
        height: 15px;
        border: 1px solid {p.border};
        border-radius: 4px;
        background: {p.field};
    }}
    QCheckBox::indicator:hover {{
        border-color: {p.accent};
    }}
    QCheckBox::indicator:checked {{
        background: {p.accent};
        border-color: {p.accent};
        image: url("{check_path}");
    }}
    QRadioButton {{
        background: transparent;
        spacing: 7px;
    }}
    QRadioButton::indicator {{
        width: 16px;
        height: 16px;
        border: 1px solid {p.border};
        border-radius: 8px;
        background: {p.field};
    }}
    QRadioButton::indicator:hover {{
        border-color: {p.accent};
    }}
    QRadioButton::indicator:checked {{
        border: 1px solid {p.accent};
        background: qradialgradient(cx:0.5, cy:0.5, radius:0.5,
            fx:0.5, fy:0.5,
            stop:0 {p.accent}, stop:0.42 {p.accent},
            stop:0.5 {p.field}, stop:1 {p.field});
    }}
    QMenuBar {{
        background: transparent;
        color: {p.text};
    }}
    QMenuBar::item {{
        padding: 5px 9px;
        background: transparent;
        border-radius: 6px;
    }}
    QMenuBar::item:selected {{
        background: {p.card_alt};
    }}
    QMenu {{
        background: {p.card};
        border: 1px solid {p.border};
        border-radius: 10px;
        padding: 6px;
    }}
    QMenu::item {{
        padding: 7px 24px 7px 14px;
        border-radius: 6px;
    }}
    QMenu::item:selected {{
        background: {p.selected};
        color: {p.text};
    }}
    QMenu::separator {{
        height: 1px;
        background: {p.border};
        margin: 5px 8px;
    }}
    QToolButton {{
        border-radius: 8px;
        padding: 4px;
    }}
    QToolButton:hover {{
        background: {p.card_alt};
    }}
    QToolButton:pressed, QToolButton:checked {{
        background: {p.selected};
    }}
    QToolButton#PickButton {{
        background: {p.card_alt};
        border: 1px solid {p.border};
        border-radius: 8px;
        padding: 7px 28px 7px 12px;
        font-weight: 600;
        color: {p.text};
    }}
    QToolButton#PickButton:hover {{
        background: {p.selected};
        border-color: {p.accent};
    }}
    QToolButton#PickButton:pressed {{
        background: {p.border};
    }}
    QToolButton#PickButton::menu-indicator {{
        image: url("{chevron}");
        subcontrol-origin: padding;
        subcontrol-position: center right;
        width: 12px;
        height: 12px;
        right: 9px;
    }}
    QLabel#Error {{
        color: {p.danger};
    }}
    QLabel#Ok {{
        color: {p.success};
    }}
    QLabel#DropZone {{
        border: 1px dashed {p.border};
        border-radius: 10px;
        color: {p.muted};
        background: {p.card_alt};
        padding: 18px;
    }}
    QLabel#DropZone[dragging="true"] {{
        border-color: {p.accent};
        color: {p.accent};
        background: {p.selected};
    }}
    QTableWidget, QTableView {{
        background: {p.card};
        alternate-background-color: {p.card_alt};
        gridline-color: {p.border};
        border: 1px solid {p.border};
        border-radius: 10px;
        selection-background-color: {p.selected};
        selection-color: {p.text};
    }}
    QHeaderView::section {{
        background: {p.card_alt};
        color: {p.muted};
        border: none;
        border-bottom: 1px solid {p.border};
        padding: 7px 8px;
        font-weight: 600;
    }}
    QListWidget {{
        background: {p.field};
        border: 1px solid {p.border};
        border-radius: 8px;
    }}
    QListWidget::item {{
        padding: 6px 8px;
        border-radius: 6px;
    }}
    QListWidget::item:selected {{
        background: {p.selected};
        color: {p.text};
    }}
    QComboBox QAbstractItemView {{
        background: {p.card};
        border: 1px solid {p.border};
        selection-background-color: {p.selected};
        selection-color: {p.text};
        outline: none;
    }}
    QComboBox::drop-down {{
        subcontrol-origin: padding;
        subcontrol-position: center right;
        width: 24px;
        border: none;
        background: transparent;
    }}
    QComboBox::down-arrow {{
        image: url("{chevron}");
        width: 12px;
        height: 12px;
    }}
    QSpinBox {{
        padding-left: 8px;
        padding-right: 15px;
    }}
    QSpinBox::up-button, QSpinBox::down-button {{
        subcontrol-origin: border;
        width: 15px;
        height: 50%;
        background: transparent;
        border: none;
    }}
    QSpinBox::up-button {{
        subcontrol-position: top right;
    }}
    QSpinBox::down-button {{
        subcontrol-position: bottom right;
    }}
    QSpinBox::up-button:hover, QSpinBox::down-button:hover {{
        background: {p.selected};
        border-radius: 3px;
    }}
    QSpinBox::up-arrow {{
        image: url("{spin_up}");
        width: 7px;
        height: 4px;
    }}
    QSpinBox::down-arrow {{
        image: url("{spin_down}");
        width: 7px;
        height: 4px;
    }}
    QPushButton {{
        background: {p.card_alt};
        border: 1px solid {p.border};
        border-radius: 8px;
        padding: 7px 13px;
    }}
    QPushButton:hover {{
        background: {p.selected};
        border-color: {p.accent};
    }}
    QPushButton:pressed {{
        background: {p.border};
    }}
    QPushButton:disabled {{
        color: {p.muted};
        background: {p.card_alt};
    }}
    QPushButton#Primary {{
        background: {p.accent};
        border: 1px solid {p.accent};
        color: {p.accent_text};
        font-weight: 600;
    }}
    QPushButton#Primary:hover {{
        background: {p.accent_hover};
        border-color: {p.accent_hover};
    }}
    QPushButton#Success {{
        background: {p.success};
        border-color: {p.success};
        color: #ffffff;
        font-weight: 600;
    }}
    QPushButton#Nav {{
        text-align: left;
        padding: 9px 12px;
        border: 1px solid transparent;
        border-radius: 8px;
        background: transparent;
        color: {p.text};
        font-weight: 500;
    }}
    QPushButton#Nav:hover {{
        background: {p.card_alt};
        border-color: transparent;
    }}
    QPushButton#Nav:checked {{
        background: {p.selected};
        border-color: transparent;
        color: {p.text};
        font-weight: 600;
    }}
    QCheckBox {{
        background: transparent;
        spacing: 6px;
    }}
    QFrame#NavAccent {{
        background: {p.accent};
        border: none;
        border-radius: 2px;
    }}
    QLabel#Preview {{
        background: {p.field};
        color: {p.muted};
        border: 1px solid {p.border};
        border-radius: 10px;
    }}
    QProgressBar {{
        background: {p.card_alt};
        border: 1px solid {p.border};
        border-radius: 6px;
        text-align: center;
        height: 16px;
    }}
    QProgressBar::chunk {{
        background: {p.accent};
        border-radius: 5px;
    }}
    QScrollBar:vertical {{
        background: transparent;
        width: 10px;
        margin: 2px;
    }}
    QScrollBar::handle:vertical {{
        background: {p.border};
        border-radius: 5px;
        min-height: 30px;
    }}
    QScrollBar::add-line:vertical, QScrollBar::sub-line:vertical {{
        height: 0;
    }}
    QSplitter::handle {{
        background: transparent;
    }}
    QToolTip {{
        background: {p.card};
        color: {p.text};
        border: 1px solid {p.border};
        padding: 4px;
    }}
    """
    return base
