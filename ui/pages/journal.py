"""Qt-версия вкладки «Журнал»."""
from __future__ import annotations

import os
from pathlib import Path

from PySide6.QtGui import QColor, QFont, QTextCharFormat, QTextCursor
from PySide6.QtWidgets import (
    QCheckBox,
    QHBoxLayout,
    QLabel,
    QMessageBox,
    QPlainTextEdit,
    QPushButton,
    QVBoxLayout,
    QWidget,
)

from app_paths import log_file_path
from ui.icons import icon
from ui.logbus import BUS

LEVEL_COLORS = {
    "ok": "#1a7f37",
    "error": "#c62828",
    "info": "#5a5a5a",
}


class JournalPage(QWidget):
    def __init__(self, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self._autoscroll = True
        self._build_ui()
        self._load_from_file()
        BUS.message.connect(self._append)

    def _build_ui(self) -> None:
        layout = QVBoxLayout(self)
        layout.setContentsMargins(0, 0, 0, 0)
        layout.setSpacing(8)

        toolbar = QHBoxLayout()
        caption = QLabel(
            "Все операции программы: конвертация, генерация, печать, обновления.",
            self,
        )
        caption.setObjectName("Muted")
        toolbar.addWidget(caption)
        toolbar.addStretch(1)

        self.autoscroll_check = QCheckBox("Автопрокрутка", self)
        self.autoscroll_check.setChecked(True)
        self.autoscroll_check.toggled.connect(self._set_autoscroll)
        toolbar.addWidget(self.autoscroll_check)

        refresh = QPushButton("Обновить из файла", self)
        refresh.setIcon(icon("reset"))
        refresh.clicked.connect(self._load_from_file)
        toolbar.addWidget(refresh)

        clear = QPushButton("Очистить", self)
        clear.setIcon(icon("erase"))
        clear.clicked.connect(self._clear)
        toolbar.addWidget(clear)

        folder = QPushButton("Открыть файл журнала", self)
        folder.setIcon(icon("doc"))
        folder.clicked.connect(self._open_log_file)
        toolbar.addWidget(folder)
        layout.addLayout(toolbar)

        self.view = QPlainTextEdit(self)
        self.view.setReadOnly(True)
        self.view.setFont(QFont("Consolas", 10))
        self.view.setLineWrapMode(QPlainTextEdit.LineWrapMode.NoWrap)
        layout.addWidget(self.view, 1)

    def _load_from_file(self) -> None:
        path = log_file_path()
        if not path.is_file():
            self._append("Журнал пока пуст — операции появятся здесь.", "info")
            return
        try:
            lines = path.read_text(encoding="utf-8", errors="replace")
        except OSError as exc:
            QMessageBox.warning(self, "Журнал", f"Не удалось прочитать журнал: {exc}")
            return
        tail = lines.splitlines()[-3000:]
        self.view.clear()
        fmt = QTextCharFormat()
        cursor = self.view.textCursor()
        for line in tail:
            level = "info"
            if "Ошибка" in line or "ошибка" in line or "не удалось" in line.lower():
                level = "error"
            elif "установлено" in line.lower() or "готово" in line.lower():
                level = "ok"
            fmt.setForeground(QColor(LEVEL_COLORS.get(level, "#5a5a5a")))
            cursor.movePosition(QTextCursor.MoveOperation.End)
            cursor.insertText(line + "\n", fmt)
        self._scroll_to_end()

    def _append(self, text: str, level: str = "info") -> None:
        fmt = QTextCharFormat()
        fmt.setForeground(QColor(LEVEL_COLORS.get(level, LEVEL_COLORS["info"])))
        cursor = self.view.textCursor()
        cursor.movePosition(QTextCursor.MoveOperation.End)
        cursor.insertText(text + "\n", fmt)
        self._scroll_to_end()

    def _scroll_to_end(self) -> None:
        if self._autoscroll:
            self.view.verticalScrollBar().setValue(
                self.view.verticalScrollBar().maximum())

    def _set_autoscroll(self, enabled: bool) -> None:
        self._autoscroll = bool(enabled)

    def _clear(self) -> None:
        self.view.clear()

    def _open_log_file(self) -> None:
        path = log_file_path()
        if not path.is_file():
            QMessageBox.information(self, "Журнал", "Файл журнала ещё не создан.")
            return
        os.startfile(str(Path(path)))  # noqa: S606
