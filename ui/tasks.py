"""Фоновые задачи для Qt-интерфейса: работа вне главного потока."""
from __future__ import annotations

from typing import Any, Callable

from PySide6.QtCore import QThread, Signal


class FnThread(QThread):
    done = Signal(object)
    failed = Signal(str)
    progress = Signal(int, int)
    note = Signal(str)

    def __init__(self, fn: Callable[["FnThread"], Any], parent=None) -> None:
        super().__init__(parent)
        self._fn = fn

    def report(self, done: int, total: int) -> None:
        self.progress.emit(int(done), int(total))

    def emit_note(self, message: str) -> None:
        self.note.emit(str(message))

    def run(self) -> None:
        try:
            result = self._fn(self)
        except Exception as exc:
            self.failed.emit(str(exc) or exc.__class__.__name__)
            return
        self.done.emit(result)
