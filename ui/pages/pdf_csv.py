"""Qt-версия вкладки «PDF → CSV»."""
from __future__ import annotations

import os
import threading
from pathlib import Path

from PySide6.QtCore import Qt
from PySide6.QtGui import QDragEnterEvent, QDropEvent
from PySide6.QtWidgets import (
    QButtonGroup,
    QCheckBox,
    QDialog,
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
    QRadioButton,
    QVBoxLayout,
    QWidget,
)

from converter import (
    ConversionCancelled,
    ConversionError,
    code_identification,
    decode_pdf,
    full_code_str,
    validate_code_structure,
    write_codes_csv,
    write_codes_xlsx,
)
from ui.logbus import log_event
from ui.icons import icon
from ui.settings import Settings
from ui.tasks import FnThread


def find_pdf_files(source: Path) -> list[Path]:
    if source.is_file():
        return [source] if source.suffix.lower() == ".pdf" else []
    if source.is_dir():
        return sorted(
            (p for p in source.rglob("*")
             if p.is_file() and p.suffix.lower() == ".pdf"),
            key=lambda p: str(p).casefold(),
        )
    return []


def allocate_output_paths(pdf_files: list[Path]) -> list[tuple[Path, Path]]:
    used: set[str] = set()
    jobs: list[tuple[Path, Path]] = []
    for pdf in pdf_files:
        base = f"{pdf.stem}_decoded_codes"
        name = f"{base}.csv"
        suffix = 2
        while str(pdf.parent / name).casefold() in used:
            name = f"{base}_{suffix}.csv"
            suffix += 1
        out = pdf.parent / name
        used.add(str(out).casefold())
        jobs.append((pdf, out))
    return jobs


def default_combined_output_path(source: Path) -> Path:
    if source.is_dir():
        folder = source.name or source.drive.rstrip(":\\/") or "result"
        return source / f"{folder}.csv"
    return source.with_suffix(".csv")


class DropZone(QLabel):
    def __init__(self, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self.setText("Перетащите PDF-файлы или папку сюда")
        self.setAlignment(Qt.AlignmentFlag.AlignCenter)
        self.setMinimumHeight(64)
        self.setObjectName("DropZone")

    def set_dragging(self, active: bool) -> None:
        self.setProperty("dragging", active)
        self.style().unpolish(self)
        self.style().polish(self)


class PdfCsvPage(QWidget):
    def __init__(self, settings: Settings, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self.settings = settings
        self._files: list[Path] = []
        self._last_codes: list = []
        self._last_dir: Path | None = None
        self._busy = False
        self._cancel = threading.Event()
        self._threads: list[FnThread] = []
        self.setAcceptDrops(True)
        self._build_ui()

    def _build_ui(self) -> None:
        layout = QVBoxLayout(self)
        layout.setContentsMargins(0, 0, 0, 0)
        layout.setSpacing(10)

        card = QFrame(self)
        card.setObjectName("Card")
        body = QVBoxLayout(card)
        body.setContentsMargins(16, 14, 16, 14)
        body.setSpacing(10)

        self.drop = DropZone(card)
        body.addWidget(self.drop)

        grid = QGridLayout()
        grid.setHorizontalSpacing(10)
        grid.setVerticalSpacing(12)
        grid.setColumnStretch(1, 1)

        grid.addWidget(QLabel("Источник:", card), 0, 0)
        self.source_edit = QLineEdit(card)
        self.source_edit.setReadOnly(True)
        self.source_edit.setPlaceholderText("PDF-файл или папка")
        grid.addWidget(self.source_edit, 0, 1)
        pick_file = QPushButton("Выбрать PDF", card)
        pick_file.setIcon(icon("doc"))
        pick_file.clicked.connect(self._pick_files)
        grid.addWidget(pick_file, 0, 2)
        pick_folder = QPushButton("Выбрать папку", card)
        pick_folder.setIcon(icon("folder"))
        pick_folder.clicked.connect(self._pick_folder)
        grid.addWidget(pick_folder, 0, 3)

        self.merge_check = QCheckBox("Объединять в один CSV файл", card)
        self.merge_check.toggled.connect(self._on_merge_toggled)
        grid.addWidget(self.merge_check, 1, 1, 1, 3)

        grid.addWidget(QLabel("Общий CSV:", card), 2, 0)
        self.output_edit = QLineEdit(card)
        self.output_edit.setPlaceholderText("путь к общему CSV")
        self.output_edit.setEnabled(False)
        grid.addWidget(self.output_edit, 2, 1)
        self.output_button = QPushButton("Выбрать файл", card)
        self.output_button.setIcon(icon("save"))
        self.output_button.setEnabled(False)
        self.output_button.clicked.connect(self._pick_output)
        grid.addWidget(self.output_button, 2, 2)
        body.addLayout(grid)

        escape_box = QGroupBox("Разделитель GS в CSV", card)
        escape_layout = QVBoxLayout(escape_box)
        escape_layout.setSpacing(4)
        self.escape_group = QButtonGroup(self)
        for index, (label, value) in enumerate((
            ("Символ GS (обычный)", "gs"),
            ("Для 1С (GS заменён на \\x1d)", "1c"),
            ("Для OZON (GS заменён на \\u001d)", "ozon"),
        )):
            radio = QRadioButton(label, escape_box)
            radio.setProperty("mode", value)
            self.escape_group.addButton(radio, index)
            escape_layout.addWidget(radio)
            if value == "gs":
                radio.setChecked(True)
        body.addWidget(escape_box)

        hint = QLabel(
            "Для папки PDF-файлы ищутся рекурсивно. "
            "По умолчанию CSV сохраняются рядом с исходными PDF.", card)
        hint.setObjectName("Muted")
        hint.setWordWrap(True)
        body.addWidget(hint)

        buttons = QHBoxLayout()
        buttons.setSpacing(10)
        self.start_button = QPushButton("Начать конвертацию", card)
        self.start_button.setIcon(icon("play"))
        self.start_button.setObjectName("Primary")
        self.start_button.clicked.connect(self._start)
        buttons.addWidget(self.start_button)
        self.stop_button = QPushButton("Остановить", card)
        self.stop_button.setIcon(icon("stop"))
        self.stop_button.setEnabled(False)
        self.stop_button.clicked.connect(self._stop)
        buttons.addWidget(self.stop_button)
        open_folder = QPushButton("Перейти в папку", card)
        open_folder.setIcon(icon("folder"))
        open_folder.clicked.connect(self._open_output_folder)
        buttons.addWidget(open_folder)
        open_codes = QPushButton("Открыть код", card)
        open_codes.setIcon(icon("code"))
        open_codes.clicked.connect(self._show_codes)
        buttons.addWidget(open_codes)
        excel = QPushButton("Выгрузить Excel", card)
        excel.setIcon(icon("table"))
        excel.clicked.connect(self._export_excel)
        buttons.addWidget(excel)
        buttons.addStretch(1)
        self.status_label = QLabel("Выберите PDF-файл или папку", card)
        self.status_label.setObjectName("Muted")
        buttons.addWidget(self.status_label)
        body.addLayout(buttons)

        self.progress = QProgressBar(card)
        self.progress.setRange(0, 1)
        self.progress.setValue(0)
        body.addWidget(self.progress)

        self.log = QPlainTextEdit(card)
        self.log.setReadOnly(True)
        self.log.setMaximumHeight(170)
        body.addWidget(self.log)

        layout.addWidget(card, 1)
        self._on_merge_toggled(False)

    def _pick_files(self) -> None:
        files, _ = QFileDialog.getOpenFileNames(
            self, "Выберите PDF-файлы", str(self._initial_dir()),
            "PDF (*.pdf);;Все файлы (*.*)")
        if files:
            self._set_files([Path(f) for f in files])

    def _pick_folder(self) -> None:
        folder = QFileDialog.getExistingDirectory(
            self, "Выберите папку с PDF", str(self._initial_dir()))
        if folder:
            self._set_files([Path(folder)])

    def _pick_output(self) -> None:
        path, _ = QFileDialog.getSaveFileName(
            self, "Общий CSV", self.output_edit.text() or str(Path.home() / "result.csv"),
            "CSV (*.csv)")
        if path:
            self.output_edit.setText(path)
            self.output_edit.setCursorPosition(0)

    def _initial_dir(self) -> Path:
        last = self.settings.get("last_dir")
        if isinstance(last, str) and Path(last).is_dir():
            return Path(last)
        return Path.home()

    def _set_files(self, files: list[Path]) -> None:
        self._files = files
        source = files[0]
        self.source_edit.setText(
            str(source) if len(files) == 1 else f"{source} (+{len(files) - 1})")
        self.source_edit.setCursorPosition(0)
        if self.merge_check.isChecked() and not self.output_edit.text().strip():
            self.output_edit.setText(str(default_combined_output_path(source)))
            self.output_edit.setCursorPosition(0)
        count = len(find_pdf_files(source)) if len(files) == 1 else len(files)
        self.status_label.setText(f"Найдено PDF: {count}")
        self.settings.remember_dir(str(source if source.is_dir() else source.parent))

    def _on_merge_toggled(self, checked: bool) -> None:
        self.output_edit.setEnabled(checked)
        self.output_button.setEnabled(checked)
        if checked:
            if self._files and not self.output_edit.text().strip():
                self.output_edit.setText(
                    str(default_combined_output_path(self._files[0])))
                self.output_edit.setCursorPosition(0)
        else:
            self.output_edit.clear()

    def _escape_mode(self) -> str:
        button = self.escape_group.checkedButton()
        return button.property("mode") if button is not None else "gs"

    def _append_log(self, text: str) -> None:
        self.log.appendPlainText(text)

    def dragEnterEvent(self, event: QDragEnterEvent) -> None:
        if event.mimeData().hasUrls():
            event.acceptProposedAction()
            self.drop.set_dragging(True)

    def dragLeaveEvent(self, event) -> None:  # noqa: N802
        self.drop.set_dragging(False)
        super().dragLeaveEvent(event)

    def dropEvent(self, event: QDropEvent) -> None:
        self.drop.set_dragging(False)
        paths = [Path(url.toLocalFile()) for url in event.mimeData().urls()]
        pdf_paths = [p for p in paths if p.suffix.lower() == ".pdf"]
        folders = [p for p in paths if p.is_dir()]
        if pdf_paths:
            self._set_files(pdf_paths)
        elif folders:
            self._set_files([folders[0]])
        event.acceptProposedAction()

    def _start(self) -> None:
        if self._busy:
            return
        if not self._files:
            QMessageBox.warning(self, "Ошибка", "Не выбран PDF-файл или папка")
            return
        source = self._files[0]
        if len(self._files) == 1 and not source.exists():
            QMessageBox.warning(self, "Ошибка", f"Источник не найден:\n{source}")
            return

        merge = self.merge_check.isChecked()
        combined: Path | None = None
        if merge:
            text = self.output_edit.text().strip()
            if not text:
                QMessageBox.warning(self, "Ошибка", "Не указан путь к общему CSV")
                return
            combined = Path(text)
            if combined.suffix.lower() != ".csv":
                QMessageBox.warning(
                    self, "Ошибка", "Путь к общему файлу должен иметь расширение .csv")
                return
            if combined.exists() and not QMessageBox.question(
                self, "Перезапись CSV",
                f"Файл уже существует:\n{combined}\n\nПерезаписать его?",
            ) == QMessageBox.StandardButton.Yes:
                return

        pdf_files = (list(self._files) if len(self._files) > 1
                     else find_pdf_files(source))
        if not pdf_files:
            QMessageBox.information(
                self, "PDF → CSV", "В выбранном источнике нет PDF-файлов.")
            return

        self.log.clear()
        self._cancel = threading.Event()
        self._busy = True
        self.start_button.setEnabled(False)
        self.stop_button.setEnabled(True)
        self.progress.setRange(0, len(pdf_files))
        self.progress.setValue(0)
        self.status_label.setText("Конвертация...")
        self._last_dir = pdf_files[0].parent if pdf_files else None
        mode = self._escape_mode()

        def work(thread: FnThread):
            jobs = allocate_output_paths(pdf_files)
            ok = failed = 0
            cancelled = False
            combined_codes: list = []
            mode_names = {
                "gs": "символ GS (обычный)",
                "1c": "для 1С (\\x1d)",
                "ozon": "для OZON (\\u001d)",
            }
            thread.emit_note(f"Найдено PDF: {len(jobs)}; разделитель GS: "
                             f"{mode_names.get(mode, mode)}")
            for index, (pdf_path, csv_path) in enumerate(jobs, start=1):
                if self._cancel.is_set():
                    cancelled = True
                    break
                thread.emit_note(f"[{index}/{len(jobs)}] {pdf_path.name}")
                try:
                    decoded = decode_pdf(
                        pdf_path,
                        log=thread.emit_note,
                        cancel_event=self._cancel,
                    )
                    if not decoded.codes:
                        raise ConversionError(
                            "В PDF не найдено ни одного кода DataMatrix — CSV не создан")
                    if merge:
                        combined_codes.extend(decoded.codes)
                    else:
                        write_codes_csv(
                            csv_path, list(decoded.codes),
                            escape_csv=False, escape_mode=mode)
                    ok += 1
                    thread.emit_note(
                        f"Готово: {decoded.code_count} кодов, "
                        f"уникальных {decoded.unique_code_count}")
                except ConversionCancelled:
                    cancelled = True
                    thread.emit_note("Остановлено пользователем")
                    break
                except Exception as exc:
                    failed += 1
                    thread.emit_note(f"Ошибка: {exc}")
                thread.report(index, len(jobs))
            if merge and combined_codes and not cancelled and combined is not None:
                write_codes_csv(combined, combined_codes,
                                escape_csv=False, escape_mode=mode)
                thread.emit_note(f"Общий CSV: {combined}")
            return {
                "ok": ok,
                "failed": failed,
                "cancelled": cancelled,
                "codes": combined_codes,
            }

        thread = FnThread(work, self)
        thread.note.connect(self._append_log)
        thread.progress.connect(self._on_progress)
        thread.done.connect(self._on_done)
        thread.failed.connect(self._on_failed)
        self._threads = [t for t in self._threads if t.isRunning()]
        self._threads.append(thread)
        thread.start()

    def _on_progress(self, done: int, total: int) -> None:
        self.progress.setValue(done)
        self.status_label.setText(f"Файл {done} из {total}")

    def _on_done(self, result: dict) -> None:
        self._busy = False
        self.start_button.setEnabled(True)
        self.stop_button.setEnabled(False)
        self._last_codes = result.get("codes") or []
        ok = result.get("ok", 0)
        failed = result.get("failed", 0)
        if result.get("cancelled"):
            text = f"Остановлено: готово {ok}, ошибок {failed}"
            level = "error"
        elif failed:
            text = f"Готово {ok}, ошибок {failed}"
            level = "error"
        else:
            text = f"Готово: {ok} файл(ов)"
            level = "ok"
        self.status_label.setText(text)
        self._append_log(text)
        log_event(f"PDF → CSV: {text}", level)

    def _on_failed(self, message: str) -> None:
        self._busy = False
        self.start_button.setEnabled(True)
        self.stop_button.setEnabled(False)
        self.status_label.setText(f"Ошибка: {message}")
        log_event(f"PDF → CSV: ошибка {message}", "error")

    def _stop(self) -> None:
        self._cancel.set()
        self.status_label.setText("Останавливаю...")

    def _open_output_folder(self) -> None:
        folder = self._last_dir
        if folder is None and self._files:
            source = self._files[0]
            folder = source if source.is_dir() else source.parent
        if folder is None or not Path(folder).is_dir():
            QMessageBox.information(self, "Папка", "Папка с результатом не найдена.")
            return
        os.startfile(str(folder))  # noqa: S606

    def _show_codes(self) -> None:
        if not self._last_codes:
            QMessageBox.information(
                self, "Открыть код",
                "Сначала выполните конвертацию — затем здесь появятся коды.")
            return
        dialog = QDialog(self)
        dialog.setWindowTitle("Коды из последней конвертации")
        dialog.resize(760, 520)
        layout = QVBoxLayout(dialog)
        view = QPlainTextEdit(dialog)
        view.setReadOnly(True)
        lines = []
        for index, code in enumerate(self._last_codes, start=1):
            full = full_code_str(code)
            problems = validate_code_structure(full)
            lines.append(f"{index}. {full}")
            lines.append(f"   {code_identification(full)}")
            if problems:
                lines.append("   Замечания: " + ", ".join(problems))
            lines.append("")
        view.setPlainText("\n".join(lines))
        layout.addWidget(view)
        close = QPushButton("Закрыть", dialog)
        close.setIcon(icon("cross"))
        close.clicked.connect(dialog.accept)
        row = QHBoxLayout()
        row.addStretch(1)
        row.addWidget(close)
        layout.addLayout(row)
        dialog.exec()

    def _export_excel(self) -> None:
        if not self._last_codes:
            QMessageBox.information(
                self, "Excel", "Нет кодов: сначала выполните конвертацию.")
            return
        path, _ = QFileDialog.getSaveFileName(
            self, "Сохранить Excel", str(self._initial_dir() / "codes.xlsx"),
            "Excel (*.xlsx)")
        if not path:
            return
        try:
            write_codes_xlsx(Path(path), list(self._last_codes),
                             escape_mode=self._escape_mode())
        except Exception as exc:
            QMessageBox.warning(self, "Excel", f"Не удалось сохранить: {exc}")
            return
        QMessageBox.information(self, "Excel", f"Сохранено:\n{path}")
        log_event(f"Excel сохранён: {path}", "ok")
