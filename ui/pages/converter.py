"""Qt-версия вкладки «Конвертер»."""
from __future__ import annotations

import os
from pathlib import Path

from PySide6.QtCore import Qt
from PySide6.QtGui import QDragEnterEvent, QDropEvent
from PySide6.QtWidgets import (
    QComboBox,
    QFileDialog,
    QFrame,
    QGridLayout,
    QGroupBox,
    QHBoxLayout,
    QLabel,
    QLineEdit,
    QMessageBox,
    QPlainTextEdit,
    QProgressBar,
    QPushButton,
    QVBoxLayout,
    QWidget,
)

from converter_utils import (
    CONV_SUPPORTED,
    convert as convert_file,
    ext_from_dst_label,
    ext_from_src_label,
    unique_target,
)
from ui.logbus import log_event
from ui.icons import icon
from ui.settings import Settings
from ui.tasks import FnThread

POPULAR = (
    "PDF → Word;  Word → PDF;  JPG/PNG → PDF;  PNG ↔ JPG",
    "HTML → PDF;  CSV → Excel;  Excel → CSV",
    "TXT → PDF / Word;  Markdown → HTML / PDF;  PDF → TXT",
)

SRC_LABELS = tuple(CONV_SUPPORTED.keys())
EXT_TO_LABEL = {ext_from_src_label(label).lower(): label for label in SRC_LABELS}


class ConverterPage(QWidget):
    def __init__(self, settings: Settings, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self.settings = settings
        self._file: Path | None = None
        self._last_dir: Path | None = None
        self._busy = False
        self._threads: list[FnThread] = []
        self.setAcceptDrops(True)
        self._build_ui()

    def _build_ui(self) -> None:
        layout = QVBoxLayout(self)
        layout.setContentsMargins(0, 0, 0, 0)
        layout.setSpacing(10)

        popular = QGroupBox("Популярные конверсии", self)
        popular_layout = QVBoxLayout(popular)
        for line in POPULAR:
            label = QLabel(line, popular)
            label.setObjectName("Muted")
            popular_layout.addWidget(label)
        layout.addWidget(popular)

        card = QFrame(self)
        card.setObjectName("Card")
        body = QVBoxLayout(card)
        body.setContentsMargins(16, 14, 16, 14)
        body.setSpacing(10)

        grid = QGridLayout()
        grid.setHorizontalSpacing(10)
        grid.setVerticalSpacing(12)
        grid.setColumnStretch(1, 1)

        grid.addWidget(QLabel("Файл:", card), 0, 0)
        self.file_edit = QLineEdit(card)
        self.file_edit.setPlaceholderText("выберите файл или перетащите сюда")
        self.file_edit.setReadOnly(True)
        grid.addWidget(self.file_edit, 0, 1)
        pick = QPushButton("Выбрать файл", card)
        pick.setIcon(icon("files"))
        pick.clicked.connect(self._pick_file)
        grid.addWidget(pick, 0, 2)

        grid.addWidget(QLabel("Из формата:", card), 1, 0)
        self.from_combo = QComboBox(card)
        self.from_combo.addItems(SRC_LABELS)
        self.from_combo.setMaximumWidth(280)
        self.from_combo.currentTextChanged.connect(self._refresh_targets)
        grid.addWidget(self.from_combo, 1, 1, Qt.AlignmentFlag.AlignLeft)

        grid.addWidget(QLabel("В формат:", card), 2, 0)
        self.to_combo = QComboBox(card)
        self.to_combo.setMaximumWidth(280)
        grid.addWidget(self.to_combo, 2, 1, Qt.AlignmentFlag.AlignLeft)
        self.convert_button = QPushButton("Конвертировать", card)
        self.convert_button.setIcon(icon("play"))
        self.convert_button.setObjectName("Primary")
        self.convert_button.clicked.connect(self._convert)
        grid.addWidget(self.convert_button, 2, 2)

        body.addLayout(grid)
        self._refresh_targets(self.from_combo.currentText())

        self.status_label = QLabel(
            "Выберите форматы и файл, затем нажмите «Конвертировать». "
            "Файл можно перетащить мышью.", card)
        self.status_label.setObjectName("Muted")
        self.status_label.setWordWrap(True)
        body.addWidget(self.status_label)

        buttons = QHBoxLayout()
        open_folder = QPushButton("Открыть папку", card)
        open_folder.setIcon(icon("folder"))
        open_folder.clicked.connect(self._open_folder)
        buttons.addWidget(open_folder)
        buttons.addStretch(1)
        body.addLayout(buttons)

        batch = QGroupBox("Пакетная конвертация папки", card)
        batch_layout = QGridLayout(batch)
        batch_layout.setHorizontalSpacing(10)
        batch_layout.setVerticalSpacing(12)
        batch_layout.setColumnStretch(1, 1)
        batch_layout.addWidget(QLabel("Папка:", batch), 0, 0)
        self.folder_edit = QLineEdit(batch)
        self.folder_edit.setReadOnly(True)
        batch_layout.addWidget(self.folder_edit, 0, 1)
        pick_folder = QPushButton("Выбрать папку", batch)
        pick_folder.setIcon(icon("folder"))
        pick_folder.clicked.connect(self._pick_folder)
        batch_layout.addWidget(pick_folder, 0, 2)
        self.folder_status = QLabel("", batch)
        self.folder_status.setObjectName("Muted")
        batch_layout.addWidget(self.folder_status, 1, 0, 1, 3)
        self.folder_button = QPushButton("Конвертировать папку", batch)
        self.folder_button.setIcon(icon("play"))
        self.folder_button.clicked.connect(self._convert_folder)
        batch_layout.addWidget(self.folder_button, 2, 1, Qt.AlignmentFlag.AlignLeft)
        note = QLabel(
            "Все файлы выбранного исходного формата в папке будут "
            "конвертированы; результат — рядом с каждым файлом.", batch)
        note.setObjectName("Muted")
        note.setWordWrap(True)
        batch_layout.addWidget(note, 3, 0, 1, 3)
        body.addWidget(batch)

        self.progress = QProgressBar(card)
        self.progress.setRange(0, 1)
        self.progress.setValue(0)
        body.addWidget(self.progress)

        self.log = QPlainTextEdit(card)
        self.log.setReadOnly(True)
        self.log.setMaximumHeight(140)
        body.addWidget(self.log)

        layout.addWidget(card, 1)

    def _refresh_targets(self, source_label: str) -> None:
        targets = CONV_SUPPORTED.get(source_label, [])
        self.to_combo.clear()
        self.to_combo.addItems(targets)

    def _pick_file(self) -> None:
        file, _ = QFileDialog.getOpenFileName(
            self, "Выберите файл", str(self._initial_dir()), "Все файлы (*.*)")
        if file:
            self._set_file(Path(file))

    def _pick_folder(self) -> None:
        folder = QFileDialog.getExistingDirectory(
            self, "Выберите папку", str(self._initial_dir()))
        if folder:
            self._set_folder(Path(folder))

    def _initial_dir(self) -> Path:
        last = self.settings.get("last_dir")
        if isinstance(last, str) and Path(last).is_dir():
            return Path(last)
        return Path.home()

    def _set_file(self, path: Path) -> None:
        self._file = path
        self.file_edit.setText(str(path))
        self.file_edit.setCursorPosition(0)
        label = EXT_TO_LABEL.get(path.suffix.lower())
        if label:
            self.from_combo.setCurrentText(label)
        self.status_label.setText(
            f"Файл: {path.name}. Формат: {self.from_combo.currentText()} → "
            f"{self.to_combo.currentText()}")
        self.settings.remember_dir(str(path.parent))

    def _set_folder(self, folder: Path) -> None:
        self.folder_edit.setText(str(folder))
        self.folder_edit.setCursorPosition(0)
        ext = ext_from_src_label(self.from_combo.currentText())
        count = len(list(folder.glob(f"*{ext}")))
        self.folder_status.setText(f"Файлов {ext}: {count}")
        self.settings.remember_dir(str(folder))

    def dragEnterEvent(self, event: QDragEnterEvent) -> None:
        if event.mimeData().hasUrls():
            event.acceptProposedAction()

    def dropEvent(self, event: QDropEvent) -> None:
        paths = [Path(url.toLocalFile()) for url in event.mimeData().urls()]
        for path in paths:
            if path.is_dir():
                self._set_folder(path)
                break
            if path.is_file():
                self._set_file(path)
                break
        event.acceptProposedAction()

    def _convert(self) -> None:
        if self._busy:
            return
        if self._file is None or not self._file.is_file():
            QMessageBox.warning(self, "Ошибка", "Выберите исходный файл")
            return
        source_label = self.from_combo.currentText()
        target_label = self.to_combo.currentText()
        if not target_label:
            QMessageBox.warning(self, "Ошибка", "Выберите формат результата")
            return
        try:
            target = unique_target(self._file, target_label)
        except Exception as exc:
            QMessageBox.warning(self, "Ошибка", str(exc))
            return

        self._start_busy(1)
        self.log.clear()
        src = self._file

        def work(_thread: FnThread):
            convert_file(source_label, target_label, src, target)
            return target

        def done(path) -> None:
            self._finish()
            self._last_dir = Path(path).parent
            text = f"Готово: {Path(path).name}"
            self.status_label.setText(text)
            self.log.appendPlainText(text)
            log_event(f"Конвертер: {src.name} → {Path(path).name}", "ok")

        self._run(work, done)

    def _convert_folder(self) -> None:
        if self._busy:
            return
        folder_text = self.folder_edit.text().strip()
        if not folder_text or not Path(folder_text).is_dir():
            QMessageBox.warning(self, "Ошибка", "Выберите папку")
            return
        folder = Path(folder_text)
        source_label = self.from_combo.currentText()
        target_label = self.to_combo.currentText()
        ext = ext_from_src_label(source_label)
        files = sorted(p for p in folder.glob(f"*{ext}") if p.is_file())
        if not files:
            QMessageBox.information(
                self, "Папка", f"В папке нет файлов {ext}")
            return

        self._start_busy(len(files))
        self.log.clear()

        def work(thread: FnThread):
            done_count = 0
            errors = 0
            for index, path in enumerate(files, start=1):
                try:
                    target = unique_target(path, target_label)
                    convert_file(source_label, target_label, path, target)
                    done_count += 1
                    thread.emit_note(f"[{index}/{len(files)}] {path.name} → {target.name}")
                except Exception as exc:
                    errors += 1
                    thread.emit_note(f"Ошибка {path.name}: {exc}")
                thread.report(index, len(files))
            return {"ok": done_count, "errors": errors}

        def done(result: dict) -> None:
            self._finish()
            self._last_dir = folder
            text = f"Готово {result['ok']}, ошибок {result['errors']}"
            self.status_label.setText(text)
            self.log.appendPlainText(text)
            level = "ok" if not result["errors"] else "error"
            log_event(f"Конвертер (папка): {text}", level)

        self._run(work, done)

    def _run(self, work, on_done) -> None:
        thread = FnThread(work, self)
        thread.note.connect(self.log.appendPlainText)
        thread.progress.connect(self._on_progress)
        thread.done.connect(on_done)
        thread.failed.connect(self._on_failed)
        self._threads = [t for t in self._threads if t.isRunning()]
        self._threads.append(thread)
        thread.start()

    def _on_progress(self, done: int, total: int) -> None:
        self.progress.setMaximum(total)
        self.progress.setValue(done)
        self.status_label.setText(f"Обработано {done} из {total}")

    def _start_busy(self, total: int) -> None:
        self._busy = True
        self.convert_button.setEnabled(False)
        self.folder_button.setEnabled(False)
        self.progress.setMaximum(total)
        self.progress.setValue(0)
        self.status_label.setText("Конвертация...")

    def _finish(self) -> None:
        self._busy = False
        self.convert_button.setEnabled(True)
        self.folder_button.setEnabled(True)

    def _on_failed(self, message: str) -> None:
        self._finish()
        self.status_label.setText(f"Ошибка: {message}")
        self.log.appendPlainText(f"Ошибка: {message}")
        log_event(f"Конвертер: ошибка {message}", "error")

    def _open_folder(self) -> None:
        folder = self._last_dir
        if folder is None and self._file is not None:
            folder = self._file.parent
        if folder is None or not Path(folder).is_dir():
            QMessageBox.information(self, "Папка", "Папка с результатом не найдена.")
            return
        os.startfile(str(folder))  # noqa: S606
