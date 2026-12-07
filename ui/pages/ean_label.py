"""Qt-версия вкладки «Этикетка» (EAN-13)."""
from __future__ import annotations

import os
import tempfile
from pathlib import Path

from PIL import Image
from PySide6.QtCore import Qt, QTimer
from PySide6.QtWidgets import (
    QCheckBox,
    QComboBox,
    QFileDialog,
    QFrame,
    QGridLayout,
    QGroupBox,
    QHBoxLayout,
    QLabel,
    QLineEdit,
    QMessageBox,
    QPushButton,
    QScrollArea,
    QSpinBox,
    QVBoxLayout,
    QWidget,
)

from converter import (
    choose_printer_windows,
    generate_ean_label_pdf,
    print_pdf_windows,
)
from converter_utils import gs1_check_digit
from label_dates import DATE_FORMATS, normalize_date, validate_date_text
from label_specs import ALL_LABEL_SIZES, parse_label_size
from ui.logbus import log_event
from ui import paths
from ui.icons import attach, icon
from ui.settings import Settings
from ui.tasks import FnThread
from ui.widgets import PreviewLabel


def parse_gtin(raw: str) -> tuple[str, str, str]:
    digits = "".join(ch for ch in (raw or "") if ch.isdigit())
    if not digits:
        return "", "", ""
    kinds = {8: "GTIN-8", 12: "GTIN-12 (UPC-A)",
             13: "GTIN-13 (EAN-13)", 14: "GTIN-14"}
    kind = kinds.get(len(digits))
    if kind is None:
        return "", "", "не соответствует коду: нужно 8, 12, 13 или 14 цифр"
    corrected = ""
    expected = gs1_check_digit(digits[:-1])
    if expected != int(digits[-1]):
        entered = digits
        digits = digits[:-1] + str(expected)
        corrected = (f"; контрольная цифра исправлена: "
                     f"{entered[-1]} → {digits[-1]}")
    if len(digits) == 13:
        gtin13 = digits
    elif len(digits) == 8:
        base = "00000" + digits[:7]
        gtin13 = base + str(gs1_check_digit(base))
    elif len(digits) == 12:
        base = "0" + digits[:11]
        gtin13 = base + str(gs1_check_digit(base))
    else:
        if not digits.startswith("0"):
            return "", "", ("GTIN-14 с индикатором упаковки не 0 нельзя "
                            "напечатать как EAN-13")
        gtin13 = digits[1:]
    message = f"{kind} {digits}"
    if gtin13 != digits:
        message += f" = GTIN-13 (EAN-13) {gtin13}"
    return gtin13, message + corrected, ""


def stepper(parent: QWidget) -> QSpinBox:
    spin = QSpinBox(parent)
    spin.setRange(0, 10)
    spin.setValue(0)
    spin.setSpecialValueText("авто")
    spin.setFixedWidth(72)
    return spin


class EanLabelPage(QWidget):
    def __init__(self, settings: Settings, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self.settings = settings
        self._busy = False
        self._last_pdf: Path | None = None
        self._threads: list[FnThread] = []
        self._timer = QTimer(self)
        self._timer.setSingleShot(True)
        self._timer.setInterval(300)
        self._timer.timeout.connect(self._render_preview)
        self._build_ui()

    def _build_ui(self) -> None:
        layout = QHBoxLayout(self)
        layout.setContentsMargins(0, 0, 0, 0)
        layout.setSpacing(12)

        scroll = QScrollArea(self)
        scroll.setWidgetResizable(True)
        scroll.setFrameShape(QFrame.Shape.NoFrame)
        scroll.setHorizontalScrollBarPolicy(Qt.ScrollBarPolicy.ScrollBarAlwaysOff)
        holder = QWidget()
        form = QVBoxLayout(holder)
        form.setContentsMargins(0, 0, 6, 0)
        form.setSpacing(10)

        data = QGroupBox("Данные этикетки", holder)
        grid = QGridLayout(data)
        grid.setHorizontalSpacing(10)
        grid.setVerticalSpacing(12)
        grid.setColumnStretch(1, 1)

        grid.addWidget(QLabel("GTIN:"), 0, 0)
        self.gtin_edit = QLineEdit(data)
        self.gtin_edit.setPlaceholderText("8, 12, 13 или 14 цифр")
        self.gtin_edit.setMaximumWidth(220)
        self.gtin_edit.textChanged.connect(self._on_gtin)
        grid.addWidget(self.gtin_edit, 0, 1, Qt.AlignmentFlag.AlignLeft)
        self.gtin_hint = QLabel("", data)
        self.gtin_hint.setObjectName("Muted")
        self.gtin_hint.setWordWrap(True)
        grid.addWidget(self.gtin_hint, 0, 2, 1, 2)

        grid.addWidget(QLabel("Наименование:"), 1, 0)
        self.name_edit = QLineEdit(data)
        self.name_edit.textChanged.connect(self._schedule)
        grid.addWidget(self.name_edit, 1, 1, 1, 3)

        grid.addWidget(QLabel("Заголовок:"), 2, 0)
        self.heading_edit = QLineEdit(data)
        self.heading_edit.setPlaceholderText("необязательно")
        self.heading_edit.textChanged.connect(self._schedule)
        grid.addWidget(self.heading_edit, 2, 1, 1, 3)

        grid.addWidget(QLabel("Партия:"), 3, 0)
        self.batch_edit = QLineEdit(data)
        self.batch_edit.textChanged.connect(self._schedule)
        grid.addWidget(self.batch_edit, 3, 1, 1, 3)

        grid.addWidget(QLabel("Дата произв.:"), 4, 0)
        self.date_edit, self.date_fmt, self.date_bold, self.date_size = (
            self._date_row(data, grid, 4))

        grid.addWidget(QLabel("Годен до:"), 5, 0)
        self.expiry_edit, self.expiry_fmt, self.expiry_bold, self.expiry_size = (
            self._date_row(data, grid, 5))

        grid.addWidget(QLabel("Размер этикетки (мм):"), 6, 0)
        self.size_combo = QComboBox(data)
        self.size_combo.setEditable(True)
        self.size_combo.addItems(ALL_LABEL_SIZES)
        self.size_combo.setCurrentText("30 × 20")
        self.size_combo.setMaximumWidth(150)
        self.size_combo.currentTextChanged.connect(self._schedule)
        grid.addWidget(self.size_combo, 6, 1, Qt.AlignmentFlag.AlignLeft)
        self.show_barcode = QCheckBox("Печатать штрихкод EAN-13", data)
        self.show_barcode.setChecked(True)
        self.show_barcode.toggled.connect(self._schedule)
        grid.addWidget(self.show_barcode, 6, 2, 1, 2)
        form.addWidget(data)

        style_box = QGroupBox("Оформление", holder)
        style_grid = QGridLayout(style_box)
        style_grid.setHorizontalSpacing(10)
        style_grid.setVerticalSpacing(12)
        self.bold_name = QCheckBox("Наименование жирным", style_box)
        self.bold_name.toggled.connect(self._schedule)
        style_grid.addWidget(self.bold_name, 0, 0, 1, 2)
        self.name_size = stepper(style_box)
        self.name_size.valueChanged.connect(self._schedule)
        style_grid.addWidget(self.name_size, 0, 2)
        self.bold_batch = QCheckBox("Партия жирным", style_box)
        self.bold_batch.toggled.connect(self._schedule)
        style_grid.addWidget(self.bold_batch, 1, 0, 1, 2)
        self.batch_size = stepper(style_box)
        self.batch_size.valueChanged.connect(self._schedule)
        style_grid.addWidget(self.batch_size, 1, 2)
        style_grid.setColumnStretch(3, 1)
        form.addWidget(style_box)

        buttons = QHBoxLayout()
        self.save_button = QPushButton("Сохранить PDF", holder)
        attach(self.save_button, "save")
        self.save_button.setObjectName("Primary")
        self.save_button.clicked.connect(self._save_pdf)
        buttons.addWidget(self.save_button)
        self.print_button = QPushButton("Печать", holder)
        attach(self.print_button, "printer")
        self.print_button.clicked.connect(self._print)
        buttons.addWidget(self.print_button)
        open_pdf = QPushButton("Открыть PDF", holder)
        attach(open_pdf, "doc")
        open_pdf.clicked.connect(self._open_pdf)
        buttons.addWidget(open_pdf)
        reset = QPushButton("Сброс", holder)
        attach(reset, "reset")
        reset.clicked.connect(self._reset)
        buttons.addWidget(reset)
        buttons.addStretch(1)
        form.addLayout(buttons)

        self.status_label = QLabel(
            "Заполните GTIN и поля — макет обновится автоматически.", holder)
        self.status_label.setObjectName("Muted")
        self.status_label.setWordWrap(True)
        form.addWidget(self.status_label)
        form.addStretch(1)

        scroll.setWidget(holder)
        layout.addWidget(scroll, 3)

        preview_card = QFrame(self)
        preview_card.setObjectName("Card")
        preview_layout = QVBoxLayout(preview_card)
        preview_layout.setContentsMargins(12, 10, 12, 12)
        caption = QLabel("Макет этикетки (пример)", preview_card)
        caption.setObjectName("Muted")
        preview_layout.addWidget(caption)
        self.preview = PreviewLabel(preview_card)
        self.preview.setObjectName("Preview")
        self.preview.setText("Заполните поля этикетки")
        preview_layout.addWidget(self.preview, 1)
        layout.addWidget(preview_card, 2)

    def _date_row(self, parent: QWidget, grid: QGridLayout, row: int):
        holder = QHBoxLayout()
        edit = QLineEdit(parent)
        edit.setMaximumWidth(130)
        edit.setPlaceholderText("ММ.ГГГГ")
        edit.textChanged.connect(self._schedule)
        holder.addWidget(edit)
        fmt = QComboBox(parent)
        fmt.addItems(DATE_FORMATS)
        fmt.setMaximumWidth(120)
        fmt.currentTextChanged.connect(self._schedule)
        holder.addWidget(fmt)
        bold = QCheckBox("Жирн.", parent)
        bold.toggled.connect(self._schedule)
        holder.addWidget(bold)
        spin = stepper(parent)
        spin.valueChanged.connect(self._schedule)
        holder.addWidget(spin)
        holder.addStretch(1)
        grid.addLayout(holder, row, 1, 1, 3)
        return edit, fmt, bold, spin

    def _on_gtin(self, text: str) -> None:
        digits = "".join(ch for ch in text if ch.isdigit())[:14]
        if digits != text:
            self.gtin_edit.blockSignals(True)
            self.gtin_edit.setText(digits)
            self.gtin_edit.blockSignals(False)
        gtin13, message, error = parse_gtin(digits)
        if not digits:
            self.gtin_hint.setText("")
        elif error:
            self.gtin_hint.setText(error[0].upper() + error[1:])
            self.gtin_hint.setObjectName("Error")
        else:
            self.gtin_hint.setText(message)
            self.gtin_hint.setObjectName("Ok")
        self._schedule()

    def _schedule(self, *_args) -> None:
        self._timer.start()

    def _size_value(self, spin: QSpinBox) -> float | None:
        return float(spin.value()) if spin.value() > 0 else None

    def _collect(self) -> dict | None:
        gtin, _message, error = parse_gtin(self.gtin_edit.text())
        name = self.name_edit.text().strip()
        batch = self.batch_edit.text().strip()
        heading = self.heading_edit.text().strip()

        def norm(raw: str, fmt: str) -> str:
            problem = validate_date_text(raw, fmt, allow_future=True)
            if problem:
                raise ValueError(problem)
            return normalize_date(raw, fmt)

        try:
            date = norm(self.date_edit.text().strip(), self.date_fmt.currentText())
            expiry = norm(self.expiry_edit.text().strip(),
                          self.expiry_fmt.currentText())
        except ValueError as exc:
            raise ValueError(str(exc))

        if error:
            raise ValueError(f"GTIN {error}.")
        if not (gtin or name or date or expiry or batch):
            raise ValueError(
                "Заполните хотя бы одно поле: GTIN, наименование, дату или партию.")
        try:
            size_w, size_h = parse_label_size(self.size_combo.currentText())
        except ValueError as exc:
            raise ValueError("Выберите корректный размер этикетки") from exc
        return {
            "size_w": size_w,
            "size_h": size_h,
            "gtin": gtin,
            "name": name,
            "heading": heading,
            "production_date": date,
            "expiry": expiry,
            "batch": batch,
            "bold_name": self.bold_name.isChecked(),
            "bold_date": self.date_bold.isChecked(),
            "bold_expiry": self.expiry_bold.isChecked(),
            "bold_batch": self.bold_batch.isChecked(),
            "size_name": self._size_value(self.name_size),
            "size_date": self._size_value(self.date_size),
            "size_expiry": self._size_value(self.expiry_size),
            "size_batch": self._size_value(self.batch_size),
            "show_barcode": self.show_barcode.isChecked(),
        }

    def _render_preview(self) -> None:
        try:
            params = self._collect()
        except ValueError as exc:
            self.preview.clear_source()
            self.preview.setText(str(exc))
            return

        def work(_thread: FnThread):
            with tempfile.TemporaryDirectory() as td:
                tmp_pdf = Path(td) / "label.pdf"
                pages, err, saved = generate_ean_label_pdf(
                    tmp_pdf,
                    label_w_mm=params["size_w"],
                    label_h_mm=params["size_h"],
                    gtin=params["gtin"],
                    name=params["name"],
                    production_date=params["production_date"],
                    expiry=params["expiry"],
                    batch=params["batch"],
                    heading=params["heading"],
                    bold_name=params["bold_name"],
                    bold_date=params["bold_date"],
                    bold_expiry=params["bold_expiry"],
                    bold_batch=params["bold_batch"],
                    size_name=params["size_name"],
                    size_date=params["size_date"],
                    size_expiry=params["size_expiry"],
                    size_batch=params["size_batch"],
                    show_barcode=params["show_barcode"],
                )
                if pages == 0 or saved is None:
                    raise RuntimeError(err or "Не удалось построить макет")
                import pymupdf
                with pymupdf.open(str(saved)) as doc:
                    page = doc[0]
                    zoom = max(self.preview.width(), 320) / page.rect.width
                    pix = page.get_pixmap(
                        matrix=pymupdf.Matrix(zoom, zoom), alpha=False)
                    return Image.frombytes(
                        "RGB", (pix.width, pix.height), pix.samples)

        thread = FnThread(work, self)
        thread.done.connect(self._on_preview)
        thread.failed.connect(self._on_preview_error)
        self._threads = [t for t in self._threads if t.isRunning()]
        self._threads.append(thread)
        thread.start()

    def _on_preview(self, image: Image.Image) -> None:
        from PySide6.QtGui import QImage, QPixmap
        data = image.tobytes("raw", "RGB")
        qimage = QImage(data, image.width, image.height,
                        image.width * 3, QImage.Format.Format_RGB888)
        self.preview.set_source(QPixmap.fromImage(qimage.copy()))
        self.status_label.setText("Макет обновлён.")

    def _on_preview_error(self, message: str) -> None:
        self.preview.clear_source()
        self.preview.setText("Предпросмотр недоступен")
        self.status_label.setText(message)

    def _save_pdf(self) -> None:
        try:
            params = self._collect()
        except ValueError as exc:
            QMessageBox.warning(self, "Этикетка", str(exc))
            return
        target, _ = QFileDialog.getSaveFileName(
            self, "Сохранить этикетку",
            str(paths.output_dir(self.settings) / "label.pdf"),
            "PDF (*.pdf)")
        if not target:
            return
        paths.set_output_dir(self.settings, Path(target).parent)
        self._busy = True
        self.save_button.setEnabled(False)

        def work(_thread: FnThread):
            pages, err, saved = generate_ean_label_pdf(
                Path(target),
                label_w_mm=params["size_w"],
                label_h_mm=params["size_h"],
                gtin=params["gtin"],
                name=params["name"],
                production_date=params["production_date"],
                expiry=params["expiry"],
                batch=params["batch"],
                heading=params["heading"],
                bold_name=params["bold_name"],
                bold_date=params["bold_date"],
                bold_expiry=params["bold_expiry"],
                bold_batch=params["bold_batch"],
                size_name=params["size_name"],
                size_date=params["size_date"],
                size_expiry=params["size_expiry"],
                size_batch=params["size_batch"],
                show_barcode=params["show_barcode"],
            )
            if pages == 0 or saved is None:
                raise RuntimeError(err or "Не удалось сохранить PDF")
            return str(saved)

        def done(path: str) -> None:
            self._busy = False
            self.save_button.setEnabled(True)
            self._last_pdf = Path(path)
            self.status_label.setText(f"Сохранено: {path}")
            log_event(f"Этикетка сохранена: {path}", "ok")

        def failed(message: str) -> None:
            self._busy = False
            self.save_button.setEnabled(True)
            self.status_label.setText(f"Ошибка: {message}")
            log_event(f"Этикетка: ошибка {message}", "error")

        thread = FnThread(work, self)
        thread.done.connect(done)
        thread.failed.connect(failed)
        self._threads = [t for t in self._threads if t.isRunning()]
        self._threads.append(thread)
        thread.start()

    def _print(self) -> None:
        try:
            params = self._collect()
        except ValueError as exc:
            QMessageBox.warning(self, "Этикетка", str(exc))
            return
        printer, error = choose_printer_windows()
        if error:
            QMessageBox.warning(self, "Печать", error)
            return
        if not printer:
            return
        tmp_pdf = Path(tempfile.gettempdir()) / "dctools_ean_print.pdf"
        self.status_label.setText(f"Подготовка к печати: {printer}...")

        def work(_thread: FnThread):
            pages, err, saved = generate_ean_label_pdf(
                tmp_pdf,
                label_w_mm=params["size_w"],
                label_h_mm=params["size_h"],
                gtin=params["gtin"],
                name=params["name"],
                production_date=params["production_date"],
                expiry=params["expiry"],
                batch=params["batch"],
                heading=params["heading"],
                bold_name=params["bold_name"],
                bold_date=params["bold_date"],
                bold_expiry=params["bold_expiry"],
                bold_batch=params["bold_batch"],
                size_name=params["size_name"],
                size_date=params["size_date"],
                size_expiry=params["size_expiry"],
                size_batch=params["size_batch"],
                show_barcode=params["show_barcode"],
            )
            if pages == 0 or saved is None:
                raise RuntimeError(err or "Не удалось построить PDF")
            return str(saved)

        def done(path: str) -> None:
            error_text = print_pdf_windows(Path(path), printer)
            self.status_label.setText(error_text or f"Отправлено на печать: {printer}")
            log_event(error_text or f"Этикетка отправлена на печать: {printer}",
                      "error" if error_text else "ok")

        thread = FnThread(work, self)
        thread.done.connect(done)
        thread.failed.connect(lambda m: self.status_label.setText(f"Ошибка: {m}"))
        self._threads = [t for t in self._threads if t.isRunning()]
        self._threads.append(thread)
        thread.start()

    def _open_pdf(self) -> None:
        if self._last_pdf is None or not self._last_pdf.is_file():
            QMessageBox.information(
                self, "PDF", "Сначала сохраните этикетку в PDF.")
            return
        os.startfile(str(self._last_pdf))  # noqa: S606

    def _reset(self) -> None:
        for edit in (self.gtin_edit, self.name_edit, self.heading_edit,
                     self.batch_edit, self.date_edit, self.expiry_edit):
            edit.clear()
        self.preview.clear_source()
        self.preview.setText("Заполните поля этикетки")
        self.status_label.setText("Поля очищены")
