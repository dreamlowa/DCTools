"""Точка входа Qt-версии DC Tools (PySide6).

Запуск: python qt_main.py
Старый Tkinter-интерфейс остаётся доступен через python main.py до завершения
миграции.
"""
from __future__ import annotations

import sys

from PySide6.QtGui import QFont
from PySide6.QtWidgets import QApplication

from ui.main_window import MainWindow


def main() -> None:
    app = QApplication(sys.argv)
    app.setApplicationName("DC Tools")
    app.setFont(QFont("Segoe UI", 10))
    window = MainWindow()
    window.show()
    sys.exit(app.exec())


if __name__ == "__main__":
    main()
