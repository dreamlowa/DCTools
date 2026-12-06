"""Небольшие переиспользуемые виджеты для Qt-интерфейса."""
from __future__ import annotations

import re

from PySide6.QtCore import Qt
from PySide6.QtGui import QPixmap, QResizeEvent
from PySide6.QtWidgets import QLineEdit, QLabel, QSizePolicy


class DateInput(QLineEdit):
    """Поле даты: пропускает только цифры, точки ставит само."""

    def __init__(self, parent=None) -> None:
        super().__init__(parent)
        self._groups: tuple[int, ...] = (2, 4)
        self._format = "ММ.ГГГГ"
        self.textEdited.connect(self._reformat)

    def set_date_format(self, date_format: str) -> None:
        self._format = date_format
        parts = [part for part in re.split(r"[.\-/\s]+", date_format) if part]
        self._groups = tuple(len(part) for part in parts) or (2, 4)
        self._reformat(self.text())

    @property
    def max_digits(self) -> int:
        return sum(self._groups)

    def _reformat(self, text: str) -> None:
        digits = re.sub(r"\D", "", text)[: self.max_digits]
        parts: list[str] = []
        pos = 0
        for size in self._groups:
            chunk = digits[pos: pos + size]
            if not chunk:
                break
            parts.append(chunk)
            pos += size
        formatted = ".".join(parts)
        if formatted == text:
            return
        self.blockSignals(True)
        self.setText(formatted)
        self.setCursorPosition(len(formatted))
        self.blockSignals(False)
        self.textChanged.emit(formatted)



class PreviewLabel(QLabel):
    """QLabel, который хранит исходную картинку и масштабирует её под себя."""

    def __init__(self, parent=None) -> None:
        super().__init__(parent)
        self.setAlignment(Qt.AlignmentFlag.AlignCenter)
        self.setMinimumSize(280, 300)
        self.setSizePolicy(QSizePolicy.Policy.Ignored, QSizePolicy.Policy.Expanding)
        self._source = QPixmap()

    def set_source(self, pixmap: QPixmap) -> None:
        self._source = pixmap
        self._rescale()

    def clear_source(self) -> None:
        self._source = QPixmap()
        self.clear()

    def resizeEvent(self, event: QResizeEvent) -> None:
        super().resizeEvent(event)
        self._rescale()

    def _rescale(self) -> None:
        if self._source.isNull():
            return
        target = self.size()
        if target.width() < 8 or target.height() < 8:
            return
        scaled = self._source.scaled(
            target,
            Qt.AspectRatioMode.KeepAspectRatio,
            Qt.TransformationMode.SmoothTransformation,
        )
        self.setPixmap(scaled)
