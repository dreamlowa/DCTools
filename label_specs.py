"""Размеры этикеток и подбор масштаба DataMatrix — без tkinter."""
from __future__ import annotations

ALL_LABEL_SIZES = [
    "25 × 25", "30 × 20", "40 × 30", "43 × 25", "50 × 30",
    "57 × 40", "58 × 40", "58 × 60", "60 × 40", "90 × 60",
]


def float_or_none(value) -> float | None:
    """Преобразует строку в число или None, если пусто/не число/меньше 2."""
    s = str(value or "").strip().replace(",", ".")
    if not s:
        return None
    try:
        v = float(s)
    except ValueError:
        return None
    return v if v >= 2 else None


def parse_label_size(label: str) -> tuple[float, float]:
    """Разбирает строку вида '58 × 40' в (ширина, высота) в мм."""
    label = label.replace("×", "x").replace("*", "x").replace(" ", "")
    parts = label.split("x")
    if len(parts) != 2:
        raise ValueError(f"Неверный размер: {label!r}")
    w = float(parts[0])
    h = float(parts[1])
    if w <= 0 or h <= 0:
        raise ValueError("Размер этикетки должен быть положительным")
    return w, h


def dm_scale_for(size_w: float) -> int:
    """Масштаб Zint (множитель модуля) под ширину этикетки, чтобы
    DataMatrix был достаточно крупным (не меньше 10×10 мм) для сканирования."""
    # размер модуля 0.254 мм => при ширине этикетки подкручиваем масштаб
    # ориентировочно: на 40 мм ширины ~ scale 4, на 58 мм ~ scale 6
    if size_w <= 40:
        return 4
    if size_w <= 50:
        return 5
    if size_w <= 60:
        return 6
    return 8


def sizes_for_group(group: str) -> list[str]:
    """Доступные размеры этикеток в зависимости от выбранной группы."""
    if group in ("Медизделия", "Косметика", "— без группы —"):
        return list(ALL_LABEL_SIZES)
    if group in ("Духи/парфюмерия",):
        return ["25 × 25", "30 × 20", "43 × 25", "58 × 40"]
    if group == "Лёгкая промышленность":
        return ["40 × 30", "50 × 30", "58 × 40", "58 × 60", "60 × 40", "90 × 60"]
    if group == "Антисептики":
        return ["30 × 20", "43 × 25", "58 × 40"]
    return list(ALL_LABEL_SIZES)
