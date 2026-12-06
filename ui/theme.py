"""Тема оформления для Qt-интерфейса: палитра и таблица стилей.

Палитра темы «PyDracula» повторяет цвета проекта PyDracula (MIT, автор
Wanderson M. Pimenta): графит #282c34/#21252b, акцент #bd93f9, действие
#ff79c6. Взяты только значения цветов и приёмы оформления — код QSS написан
заново под наши имена объектов.
"""
from __future__ import annotations

from dataclasses import dataclass
from pathlib import Path

ASSETS = Path(__file__).resolve().parent / "assets"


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


DRACULA = Palette(
    bg="#282c34",
    card="#21252b",
    card_alt="#2c313a",
    border="#3a4150",
    text="#dddddd",
    muted="#8a93a6",
    accent="#bd93f9",
    accent_hover="#cba6ff",
    accent_text="#1e1f29",
    success="#50fa7b",
    warn="#ffb86c",
    danger="#ff5555",
    field="#1b1d23",
    selected="#3d4658",
)

THEMES = {"light": LIGHT, "dark": DARK, "dracula": DRACULA}
THEME_LABELS = {
    "light": "Светлая тема",
    "dark": "Тёмная тема",
    "dracula": "Тема PyDracula",
}
THEME_ORDER = ("light", "dark", "dracula")


def palette(theme: str | bool) -> Palette:
    if isinstance(theme, bool):
        return DARK if theme else LIGHT
    return THEMES.get(theme, LIGHT)


def stylesheet(theme: str | bool) -> str:
    name = "dark" if theme is True else "light" if theme is False else theme
    p = palette(name)
    dracula = name == "dracula"
    check_path = (ASSETS / "check.svg").as_posix()
    chevron = (ASSETS / "chevron-down.svg").as_posix()
    spin_up = (ASSETS / "spin-up.svg").as_posix()
    spin_down = (ASSETS / "spin-down.svg").as_posix()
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
        margin-top: 10px;
        padding: 14px 14px 12px 14px;
        font-weight: 600;
    }}
    QGroupBox::title {{
        subcontrol-origin: margin;
        left: 12px;
        top: 2px;
        padding: 0 6px;
        color: {p.muted};
        background: {p.card};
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
        padding-right: 18px;
    }}
    QSpinBox::up-button, QSpinBox::down-button {{
        subcontrol-origin: border;
        width: 16px;
        background: transparent;
        border: none;
    }}
    QSpinBox::up-button {{
        subcontrol-position: top right;
        margin: 3px 2px 0 0;
    }}
    QSpinBox::down-button {{
        subcontrol-position: bottom right;
        margin: 0 2px 3px 0;
    }}
    QSpinBox::up-arrow {{
        image: url("{spin_up}");
        width: 8px;
        height: 5px;
    }}
    QSpinBox::down-arrow {{
        image: url("{spin_down}");
        width: 8px;
        height: 5px;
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
        border-left: 3px solid transparent;
        border-radius: 8px;
        background: transparent;
        color: {p.text};
        font-weight: 500;
    }}
    QPushButton#Nav:hover {{
        background: {p.card_alt};
        border-color: transparent;
        border-left: 3px solid {p.border};
    }}
    QPushButton#Nav:checked {{
        background: {p.selected};
        border-color: transparent;
        border-left: 3px solid {p.accent};
        color: {p.text};
        font-weight: 600;
    }}
    QCheckBox {{
        background: transparent;
        spacing: 6px;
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
    if dracula:
        return base + f"""
    /* Слой в стиле PyDracula: плоские поля, капсульные галочки, цветная полоса
       выделения, скруглённый ползунок прокрутки. */
    QLineEdit, QComboBox, QSpinBox, QPlainTextEdit, QTextEdit {{
        border: 2px solid {p.field};
        border-radius: 5px;
        selection-background-color: #ff79c6;
        selection-color: #ffffff;
    }}
    QLineEdit:hover, QComboBox:hover, QSpinBox:hover,
    QPlainTextEdit:hover, QTextEdit:hover {{
        border: 2px solid #404758;
    }}
    QLineEdit:focus, QComboBox:focus, QSpinBox:focus,
    QPlainTextEdit:focus, QTextEdit:focus {{
        border: 2px solid #5b657c;
    }}
    QCheckBox::indicator {{
        border-radius: 10px;
        border: 2px solid {p.card_alt};
        background: {p.card_alt};
    }}
    QCheckBox::indicator:checked {{
        background: {p.accent};
        border-color: {p.accent};
    }}
    QPushButton {{
        border-radius: 5px;
    }}
    QPushButton#Nav {{
        border-left: 3px solid transparent;
        border-radius: 4px;
    }}
    QPushButton#Nav:checked {{
        border-left: 3px solid {p.accent};
        background: {p.card_alt};
        border-color: transparent;
    }}
    QPushButton#Nav:hover {{
        background: {p.card_alt};
        border-color: transparent;
        border-left: 3px solid rgba(189, 147, 249, 120);
    }}
    QProgressBar {{
        border-radius: 4px;
    }}
    QProgressBar::chunk {{
        background: {p.accent};
        border-radius: 3px;
    }}
    QScrollBar::handle:vertical {{
        background: {p.accent};
        border-radius: 4px;
        min-height: 25px;
    }}
    QScrollBar::handle:horizontal {{
        background: {p.accent};
        border-radius: 4px;
        min-width: 25px;
    }}
    QToolTip {{
        border: none;
        border-left: 2px solid #ff79c6;
        padding-left: 8px;
    }}
    """
    return base
