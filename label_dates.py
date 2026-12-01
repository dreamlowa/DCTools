"""Чистая логика работы с датами этикеток — без tkinter.

Используется вкладками «CSV → DataMatrix» и «Этикетка», а также тестами.
"""
from __future__ import annotations

import calendar
import datetime
import re

DATE_FORMATS = ("ММ.ГГГГ", "ММ.ГГ", "ДД.ММ.ГГГГ", "ДД.ММ.ГГ")


def validate_date_text(text: str, date_format: str = "ММ.ГГГГ",
                       allow_future: bool = False) -> str | None:
    """Проверяет дату в одном из 4 форматов.

    ММ.ГГГГ / ММ.ГГ / ДД.ММ.ГГГГ / ДД.ММ.ГГ.
    Возвращает None, если дата валидна, или текст ошибки.
    allow_future=False — будущее запрещено (дата производства);
    allow_future=True — будущее допускается (срок годности).
    Для 2-значного года (ГГ) год интерпретируется как 2000+ГГ.
    """
    text = text.strip()
    if not text:
        return None  # поле пустое — не ошибка (дата опциональна)
    today = datetime.date.today()
    try:
        parts = text.split(".")
        full_year = date_format.endswith("ГГГГ")
        if len(parts) == 3:
            if date_format not in ("ДД.ММ.ГГГГ", "ДД.ММ.ГГ"):
                return "Неверный формат даты: ожидается ММ.ГГГГ / ММ.ГГ"
            day, month, year = (int(p) for p in parts)
            if day < 1 or day > 31:
                return f"Нет такого дня: {day}"
            if month < 1 or month > 12:
                return f"Нет такого месяца: {month}"
            calendar_year = year + 2000 if not full_year else year
            if year < 0 or year > 99 and not full_year:
                return "Год из двух цифр: 00..99"
            if full_year and year < 1900:
                return "Год не может быть раньше 1900"
            max_day = calendar.monthrange(calendar_year, month)[1]
            if day > max_day:
                return f"В месяце {month:02d} только {max_day} дней"
            try:
                d = datetime.date(calendar_year, month, day)
            except ValueError:
                return "Неверная дата"
            if not allow_future and d > today:
                return "Дата производства не может быть позже сегодняшнего дня"
            return None
        elif len(parts) == 2:
            if date_format not in ("ММ.ГГГГ", "ММ.ГГ"):
                return "Неверный формат даты: ожидается ДД.ММ.ГГГГ / ДД.ММ.ГГ"
            month, year = (int(p) for p in parts)
            if month < 1 or month > 12:
                return f"Нет такого месяца: {month}"
            calendar_year = year + 2000 if not full_year else year
            if not full_year and (year < 0 or year > 99):
                return "Год из двух цифр: 00..99"
            if full_year and year < 1900:
                return "Год не может быть раньше 1900"
            if not allow_future and (calendar_year, month) > (today.year, today.month):
                return "Дата производства не может быть позже текущего месяца"
            return None
        else:
            return f"Неверный формат даты ({date_format})"
    except Exception:
        return "Неверная дата"


def normalize_date(raw: str, fmt: str) -> str:
    """Приводит дату к выбранному формату (ДД.ММ.ГГГГ / ММ.ГГГГ).

    Пустая строка возвращается как есть. При неверном формате
    выбрасывает ValueError с понятным текстом.
    """
    raw = raw.strip()
    if not raw:
        return ""
    full = re.fullmatch(r"(\d{1,2})\.(\d{1,2})\.(\d{4})", raw)
    short = re.fullmatch(r"(\d{1,2})\.(\d{4})", raw)
    if fmt == "ДД.ММ.ГГГГ":
        if full:
            return (f"{int(full.group(1)):02d}.{int(full.group(2)):02d}."
                    f"{full.group(3)}")
        if short:
            return f"01.{int(short.group(1)):02d}.{short.group(2)}"
        raise ValueError("Ожидается дата в формате ДД.ММ.ГГГГ или ММ.ГГГГ")
    # ММ.ГГГГ
    if short:
        return f"{int(short.group(1)):02d}.{short.group(2)}"
    if full:
        return f"{int(full.group(2)):02d}.{full.group(3)}"
    raise ValueError("Ожидается дата в формате ММ.ГГГГ или ДД.ММ.ГГГГ")
