"""Общая шина журнала: события из любых вкладок и фоновых задач."""
from __future__ import annotations

import datetime
from typing import Callable

from PySide6.QtCore import QObject, Signal

from app_paths import log_file_path


class LogBus(QObject):
    message = Signal(str, str)


BUS = LogBus()

DEVICES: list[Callable[[str], None]] = []


def attach(handler: Callable[[str], None]) -> None:
    if handler not in DEVICES:
        DEVICES.append(handler)


def log_event(message: str, level: str = "info", *, to_file: bool = True) -> None:
    text = str(message).rstrip()
    stamp = datetime.datetime.now().strftime("%Y-%m-%d %H:%M:%S")
    if to_file:
        try:
            with open(log_file_path(), "a", encoding="utf-8") as fh:
                fh.write(f"[{stamp}] {text}\n")
        except OSError:
            pass
    BUS.message.emit(f"[{stamp}] {text}", level)
    for handler in list(DEVICES):
        try:
            handler(text)
        except Exception:
            pass
