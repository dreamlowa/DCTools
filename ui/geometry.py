"""Расчёт положения окна на рабочей области экрана (чистая логика)."""
from __future__ import annotations


def fit_on_screen(
    x: int,
    y: int,
    width: int,
    height: int,
    area_x: int,
    area_y: int,
    area_w: int,
    area_h: int,
    min_w: int = 0,
    min_h: int = 0,
) -> tuple[int, int, int, int]:
    """Вписать окно в рабочую область экрана, не обрезая содержимое.

    Возвращает (x, y, width, height): размер уменьшается до размеров области
    (но не меньше минимума окна), положение сдвигается внутрь области.
    """
    w = min(max(width, min_w), area_w)
    h = min(max(height, min_h), area_h)

    if x + w > area_x + area_w:
        x = area_x + area_w - w
    if x < area_x:
        x = area_x
    if y + h > area_y + area_h:
        y = area_y + area_h - h
    if y < area_y:
        y = area_y
    return x, y, w, h
