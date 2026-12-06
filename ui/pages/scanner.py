"""Qt-версия вкладки «Сканер»."""
from __future__ import annotations

import os
from pathlib import Path

from PySide6.QtCore import QObject, Qt, Signal
from PySide6.QtGui import QFont
from PySide6.QtWidgets import (
    QComboBox,
    QFileDialog,
    QFrame,
    QGroupBox,
    QHBoxLayout,
    QLabel,
    QLineEdit,
    QMessageBox,
    QPlainTextEdit,
    QPushButton,
    QVBoxLayout,
    QWidget,
)

import scanner
import scanner_devices
from converter import validate_code_structure
from ui.icons import icon
from ui.logbus import log_event


class ScannerBridge(QObject):
    code = Signal(str)
    error = Signal(str)


class ScannerPage(QWidget):
    def __init__(self, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self._codes: list[str] = []
        self._scanner = None
        self._bridge = ScannerBridge(self)
        self._bridge.code.connect(self.add_code)
        self._bridge.error.connect(self._on_com_error)
        self._build_ui()
        self._refresh_ports()

    def _build_ui(self) -> None:
        layout = QVBoxLayout(self)
        layout.setContentsMargins(0, 0, 0, 0)
        layout.setSpacing(10)

        intro = QLabel(
            "Живой приём кодов со сканера. Считанные коды накапливаются в "
            "списке ниже — их можно очистить или сохранить в CSV/Excel.",
            self)
        intro.setWordWrap(True)
        intro.setObjectName("Muted")
        layout.addWidget(intro)

        card = QFrame(self)
        card.setObjectName("Card")
        body = QVBoxLayout(card)
        body.setContentsMargins(16, 14, 16, 14)
        body.setSpacing(8)

        body.addWidget(QLabel(
            "Клавиатурный режим: поставьте курсор в поле и считайте код — "
            "Enter добавит его в список.", card))
        self.code_edit = QLineEdit(card)
        self.code_edit.setPlaceholderText("считанный код появится здесь")
        self.code_edit.returnPressed.connect(self._on_enter)
        body.addWidget(self.code_edit)

        com_box = QGroupBox("COM-порт сканера", card)
        com_layout = QHBoxLayout(com_box)
        self.port_combo = QComboBox(com_box)
        self.port_combo.setMinimumWidth(280)
        com_layout.addWidget(self.port_combo, 1)
        refresh = QPushButton("Обновить", com_box)
        refresh.setIcon(icon("reset"))
        refresh.clicked.connect(self._refresh_ports)
        com_layout.addWidget(refresh)
        self.connect_button = QPushButton("Подключиться", com_box)
        self.connect_button.setIcon(icon("plug"))
        self.connect_button.clicked.connect(self._toggle_com)
        com_layout.addWidget(self.connect_button)
        body.addWidget(com_box)

        self.com_status = QLabel("COM-порт не подключён", card)
        self.com_status.setObjectName("Muted")
        body.addWidget(self.com_status)

        buttons = QHBoxLayout()
        clear = QPushButton("Очистить список", card)
        clear.setIcon(icon("erase"))
        clear.clicked.connect(self._clear)
        buttons.addWidget(clear)
        save_csv = QPushButton("Сохранить в CSV", card)
        save_csv.setIcon(icon("save"))
        save_csv.clicked.connect(self._save_csv)
        buttons.addWidget(save_csv)
        save_xlsx = QPushButton("Экспорт в Excel", card)
        save_xlsx.setIcon(icon("table"))
        save_xlsx.clicked.connect(self._save_xlsx)
        buttons.addWidget(save_xlsx)
        buttons.addStretch(1)
        self.counter = QLabel("Считано кодов: 0", card)
        buttons.addWidget(self.counter)
        body.addLayout(buttons)

        self.view = QPlainTextEdit(card)
        self.view.setReadOnly(True)
        self.view.setFont(QFont("Consolas", 10))
        body.addWidget(self.view, 1)

        self.status_label = QLabel("", card)
        self.status_label.setWordWrap(True)
        body.addWidget(self.status_label)

        layout.addWidget(card, 1)

    def _refresh_ports(self) -> None:
        self.port_combo.clear()
        try:
            ports = scanner_devices.list_com_ports()
        except Exception as exc:
            self.com_status.setText(f"Не удалось получить список портов: {exc}")
            return
        for port in ports:
            label = f"{port.name or port.device} [{port.device}]"
            self.port_combo.addItem(label, port.device)
        if not ports:
            self.port_combo.addItem("— портов не найдено —", "")
        self.com_status.setText(
            f"Портов найдено: {len(ports)}" if ports else "COM-порты не найдены")

    def _toggle_com(self) -> None:
        if self._scanner is not None:
            self._disconnect_com()
            return
        device = self.port_combo.currentData()
        if not device:
            QMessageBox.information(
                self, "Сканер", "COM-порт не выбран — подключите сканер.")
            return
        self._scanner = scanner.open_and_read(
            device,
            lambda code: self._bridge.code.emit(code),
            lambda message: self._bridge.error.emit(message),
        )
        if getattr(self._scanner, "last_error", None):
            self.com_status.setText(f"Ошибка: {self._scanner.last_error}")
            self._scanner = None
            return
        self.connect_button.setText("Отключиться")
        self.com_status.setText(f"Слушаю {device}")
        log_event(f"Сканер: подключён COM-порт {device}", "ok")

    def _disconnect_com(self) -> None:
        if self._scanner is not None:
            try:
                self._scanner.close()
            except Exception:
                pass
        self._scanner = None
        self.connect_button.setText("Подключиться")
        self.com_status.setText("COM-порт отключён")
        log_event("Сканер: COM-порт отключён")

    def _on_com_error(self, message: str) -> None:
        self.com_status.setText(f"Ошибка COM: {message}")
        log_event(f"Сканер: ошибка COM — {message}", "error")

    def _on_enter(self) -> None:
        code = self.code_edit.text().strip()
        self.code_edit.clear()
        if code:
            self.add_code(code)

    def add_code(self, raw: str) -> None:
        code = raw.strip()
        if not code:
            return
        self._codes.append(code)
        index = len(self._codes)
        self.view.appendPlainText(f"{index:>3}. {code}")
        self.counter.setText(f"Считано кодов: {len(self._codes)}")
        problems = validate_code_structure(code)
        if problems:
            self.status_label.setText("⚠ " + "; ".join(problems))
        else:
            self.status_label.setText("✓ Структура кода корректна")
        log_event(f"Сканер: считан код ({len(self._codes)})")

    def _clear(self) -> None:
        self._codes.clear()
        self.view.clear()
        self.counter.setText("Считано кодов: 0")
        self.status_label.setText("")
        log_event("Сканер: список очищен")

    def _save_csv(self) -> None:
        if not self._codes:
            QMessageBox.information(self, "CSV", "Список кодов пуст.")
            return
        path, _ = QFileDialog.getSaveFileName(
            self, "Сохранить коды", str(Path.home() / "scanned_codes.csv"),
            "CSV (*.csv)")
        if not path:
            return
        try:
            with open(path, "w", encoding="utf-8-sig", newline="") as fh:
                for code in self._codes:
                    fh.write(code.replace("\x1d", r"\x1d") + "\n")
        except OSError as exc:
            QMessageBox.warning(self, "CSV", f"Не удалось сохранить: {exc}")
            return
        QMessageBox.information(self, "CSV", f"Сохранено:\n{path}")
        log_event(f"Сканер: коды сохранены в CSV ({len(self._codes)})", "ok")

    def _save_xlsx(self) -> None:
        if not self._codes:
            QMessageBox.information(self, "Excel", "Список кодов пуст.")
            return
        path, _ = QFileDialog.getSaveFileName(
            self, "Сохранить коды", str(Path.home() / "scanned_codes.xlsx"),
            "Excel (*.xlsx)")
        if not path:
            return
        try:
            from openpyxl import Workbook
            book = Workbook()
            sheet = book.active
            sheet.title = "Коды"
            sheet.append(["№", "Код маркировки"])
            for index, code in enumerate(self._codes, start=1):
                sheet.append([index, code.replace("\x1d", r"\x1d")])
            sheet.column_dimensions["B"].width = 120
            book.save(path)
        except Exception as exc:
            QMessageBox.warning(self, "Excel", f"Не удалось сохранить: {exc}")
            return
        QMessageBox.information(self, "Excel", f"Сохранено:\n{path}")
        log_event(f"Сканер: коды сохранены в Excel ({len(self._codes)})", "ok")

    def closeEvent(self, event) -> None:  # noqa: N802
        self._disconnect_com()
        super().closeEvent(event)
