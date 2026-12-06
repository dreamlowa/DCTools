"""Точка входа DC Tools (Qt / PySide6).

Прежний Tkinter-интерфейс сохранён в tk_main.py как запасной вариант.
"""
from __future__ import annotations

import sys


def main() -> None:
    from PySide6.QtGui import QFont
    from PySide6.QtWidgets import QApplication

    from ui.main_window import MainWindow

    app = QApplication(sys.argv)
    app.setApplicationName("DC Tools")
    app.setOrganizationName("ООО Дельфин центр")
    app.setFont(QFont("Segoe UI", 10))
    window = MainWindow()
    window.show()
    # Окно не должно открываться свёрнутым (бывает после прошлого сеанса).
    from PySide6.QtCore import Qt as _Qt

    window.setWindowState(window.windowState() & ~_Qt.WindowState.WindowMinimized)
    window.raise_()
    window.activateWindow()
    sys.exit(app.exec())


if __name__ == "__main__":
    try:
        main()
    except Exception:
        import traceback
        traceback.print_exc()
        try:
            import ctypes
            ctypes.windll.user32.MessageBoxW(
                0,
                "Не удалось запустить DC Tools.\n\n"
                "Подробности записаны в журнал DCTools_log.txt.",
                "DC Tools",
                0x10,
            )
        except Exception:
            pass
        raise
