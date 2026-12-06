"""Qt-версия вкладки «Этикетки DataMatrix» (пилот миграции на PySide6)."""
from __future__ import annotations

import tempfile
import threading
from pathlib import Path

from PIL import Image
from PySide6.QtCore import Qt, QTimer
from PySide6.QtGui import QAction, QDragEnterEvent, QDropEvent, QImage, QPixmap
from PySide6.QtWidgets import (
    QCheckBox,
    QComboBox,
    QDialog,
    QFileDialog,
    QFrame,
    QGridLayout,
    QGroupBox,
    QHBoxLayout,
    QInputDialog,
    QLabel,
    QLineEdit,
    QMenu,
    QMessageBox,
    QPushButton,
    QProgressBar,
    QScrollArea,
    QSpinBox,
    QToolButton,
    QVBoxLayout,
    QWidget,
)

from converter import (
    choose_printer_windows,
    decode_pdf_codes,
    export_labels_png,
    generate_ean_label_pdf,
    generate_label_pdf,
    parse_csv_codes,
    print_pdf_windows,
    validate_codes,
)
from label_dates import DATE_FORMATS, validate_date_text
from label_specs import dm_scale_for, parse_label_size, sizes_for_group
from ui.icons import icon
from ui.settings import Settings
from ui.tasks import FnThread
from ui.widgets import PreviewLabel

GROUPS = [
    "— без группы —",
    "Медизделия",
    "Духи/парфюмерия",
    "Косметика",
    "Лёгкая промышленность",
    "Антисептики",
]

GROUP_HINTS = {
    "Медизделия": "Мин. элемент кода 0,255–0,680 мм",
    "Духи/парфюмерия": "Мин. элемент кода 0,255–0,615 мм",
    "Косметика": "Мин. элемент кода 0,255–0,615 мм; удобен формат 25×25",
    "Лёгкая промышленность": "Мин. элемент кода 0,255–0,680 мм (ППРФ №1956)",
    "Антисептики": "Мин. элемент кода 0,255–0,615 мм",
}


def pil_to_pixmap(image: Image.Image) -> QPixmap:
    if image.mode != "RGB":
        image = image.convert("RGB")
    data = image.tobytes("raw", "RGB")
    qimage = QImage(
        data, image.width, image.height, image.width * 3,
        QImage.Format.Format_RGB888,
    )
    return QPixmap.fromImage(qimage.copy())


def size_stepper(parent: QWidget) -> QSpinBox:
    spin = QSpinBox(parent)
    spin.setRange(0, 10)
    spin.setValue(0)
    spin.setSpecialValueText("авто")
    spin.setFixedWidth(66)
    return spin


class DmLabelsPage(QWidget):
    def __init__(self, settings: Settings, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self.settings = settings
        self._files: list[Path] = []
        self._pdf_cache: dict[tuple, str] = {}
        self._auto_output = ""
        self._threads: list[FnThread] = []
        self._busy = False
        self._manual_code = ""
        self._profiles = settings.profiles()
        self.setAcceptDrops(True)

        self._preview_timer = QTimer(self)
        self._preview_timer.setSingleShot(True)
        self._preview_timer.setInterval(250)
        self._preview_timer.timeout.connect(self._render_live_preview)

        self._build_ui()
        self._load_settings()

    def _build_ui(self) -> None:
        layout = QHBoxLayout(self)
        layout.setContentsMargins(0, 0, 0, 0)
        layout.setSpacing(12)

        layout.addWidget(self._build_form(), 3)

        preview_card = QFrame(self)
        preview_card.setObjectName("Card")
        preview_layout = QVBoxLayout(preview_card)
        preview_layout.setContentsMargins(12, 10, 12, 12)
        title = QLabel("Макет этикетки (пример)", preview_card)
        title.setObjectName("Muted")
        preview_layout.addWidget(title)
        self.preview = PreviewLabel(preview_card)
        self.preview.setStyleSheet(
            "background: #ffffff; border-radius: 8px; color: #6b7280;")
        self.preview.setMinimumHeight(200)
        self.preview.setText("Загрузите файл с кодами")
        preview_layout.addWidget(self.preview, 1)

        preview_buttons = QHBoxLayout()
        preview_buttons.setSpacing(6)
        btn_save_pdf = QPushButton("Сохранить PDF", preview_card)
        btn_save_pdf.setObjectName("Primary")
        btn_save_pdf.setIcon(icon("save"))
        btn_save_pdf.clicked.connect(self._generate)
        preview_buttons.addWidget(btn_save_pdf)
        btn_print = QPushButton("Печать", preview_card)
        btn_print.setIcon(icon("printer"))
        btn_print.clicked.connect(self._print)
        preview_buttons.addWidget(btn_print)
        preview_buttons.addStretch(1)
        preview_layout.addLayout(preview_buttons)
        layout.addWidget(preview_card, 1)

    def _build_form(self) -> QWidget:
        scroll = QScrollArea(self)
        scroll.setWidgetResizable(True)
        scroll.setFrameShape(QFrame.Shape.NoFrame)
        scroll.setHorizontalScrollBarPolicy(Qt.ScrollBarPolicy.ScrollBarAlwaysOff)
        holder = QWidget()
        outer = QVBoxLayout(holder)
        outer.setContentsMargins(0, 0, 6, 0)
        outer.setSpacing(10)

        outer.addWidget(self._build_data_group(holder))
        outer.addWidget(self._build_manual_group(holder))
        outer.addWidget(self._build_output_group(holder))

        self.status_label = QLabel(
            "Выберите CSV или PDF с кодами маркировки", holder)
        self.status_label.setObjectName("Muted")
        self.status_label.setWordWrap(True)
        outer.addWidget(self.status_label)

        self.progress = QProgressBar(holder)
        self.progress.setRange(0, 100)
        self.progress.setValue(0)
        self.progress.setTextVisible(True)
        self.progress.setVisible(False)
        outer.addStretch(1)

        scroll.setWidget(holder)
        return scroll

    def _build_data_group(self, parent: QWidget) -> QWidget:
        box = QGroupBox("Данные этикетки", parent)
        grid = QGridLayout(box)
        grid.setHorizontalSpacing(10)
        grid.setVerticalSpacing(12)
        grid.setColumnStretch(3, 1)

        row = 0
        grid.addWidget(QLabel("Файл CSV или PDF:", box), row, 1)
        file_row = QHBoxLayout()
        self.file_edit = QLineEdit(box)
        self.file_edit.setMinimumWidth(120)
        self.file_edit.setMaximumWidth(280)
        self.file_edit.setPlaceholderText("по одному коду в строке")
        self.file_edit.setReadOnly(True)
        file_row.addWidget(self.file_edit, 1)
        pick_button = QToolButton(box)
        pick_button.setText("Выбрать…")
        pick_button.setIcon(icon("files"))
        pick_button.setToolButtonStyle(Qt.ToolButtonStyle.ToolButtonTextBesideIcon)
        pick_button.setPopupMode(QToolButton.ToolButtonPopupMode.InstantPopup)
        pick_menu = QMenu(pick_button)
        act_files = QAction("Файлы…", pick_menu)
        act_files.triggered.connect(self._pick_files)
        pick_menu.addAction(act_files)
        act_folder = QAction("Папку…", pick_menu)
        act_folder.triggered.connect(self._pick_folder)
        pick_menu.addAction(act_folder)
        pick_button.setMenu(pick_menu)
        self.pick_button = pick_button
        file_row.addWidget(pick_button)
        grid.addLayout(file_row, row, 2, 1, 2)

        row += 1
        grid.addWidget(QLabel("Размер (мм):", box), row, 1)
        size_row = QHBoxLayout()
        self.size_combo = QComboBox(box)
        self.size_combo.setEditable(True)
        self.size_combo.addItems(sizes_for_group(""))
        self.size_combo.setMinimumWidth(110)
        self.size_combo.setMaximumWidth(150)
        self.size_combo.currentTextChanged.connect(self._schedule_preview)
        size_row.addWidget(self.size_combo)
        size_row.addStretch(1)
        grid.addLayout(size_row, row, 2, 1, 2)

        row += 1
        self.show_code = self._show_check(
            box, "Показывать на этикетке текст кода маркировки под DataMatrix.")
        grid.addWidget(self.show_code, row, 0)
        grid.addWidget(QLabel("DataMatrix:", box), row, 1)
        dm_row = QHBoxLayout()
        self.code_pos_combo = QComboBox(box)
        self.code_pos_combo.addItems(["По центру", "Слева", "Справа"])
        self.code_pos_combo.setMaximumWidth(140)
        self.code_pos_combo.currentTextChanged.connect(self._schedule_preview)
        dm_row.addWidget(self.code_pos_combo)
        self.code_bold = QCheckBox("Жирн.", box)
        self.code_bold.toggled.connect(self._schedule_preview)
        dm_row.addWidget(self.code_bold)
        self.code_size = size_stepper(box)
        self.code_size.valueChanged.connect(self._schedule_preview)
        dm_row.addWidget(self.code_size)
        self.no_dm = QCheckBox("Без ДМ", box)
        self.no_dm.setToolTip(
            "Собрать этикетку только из текстовых полей — без кода маркировки "
            "и без DataMatrix.")
        dm_row.addWidget(self.no_dm)
        dm_row.addStretch(1)
        grid.addLayout(dm_row, row, 2, 1, 2)

        row += 1
        self.show_date = self._show_check(box, "Показывать дату производства.")
        grid.addWidget(self.show_date, row, 0)
        grid.addWidget(QLabel("Дата произв.:", box), row, 1)
        self.date_edit, self.date_fmt, self.date_bold, self.date_size = (
            self._date_row(box, grid, row, allow_future=False))
        self.date_error = QLabel("", box)
        self.date_error.setObjectName("Error")
        grid.addWidget(self.date_error, row, 4)

        row += 1
        self.show_expiry = self._show_check(box, "Показывать срок годности.")
        grid.addWidget(self.show_expiry, row, 0)
        grid.addWidget(QLabel("Годен до:", box), row, 1)
        self.expiry_edit, self.expiry_fmt, self.expiry_bold, self.expiry_size = (
            self._date_row(box, grid, row, allow_future=True))
        self.expiry_error = QLabel("", box)
        self.expiry_error.setObjectName("Error")
        grid.addWidget(self.expiry_error, row, 4)

        row += 1
        self.show_batch = self._show_check(box, "Показывать номер партии.")
        grid.addWidget(self.show_batch, row, 0)
        grid.addWidget(QLabel("Партия:", box), row, 1)
        self.batch_edit, self.batch_bold, self.batch_size = (
            self._text_row(box, grid, row))

        row += 1
        self.show_name = self._show_check(box, "Показывать наименование.")
        grid.addWidget(self.show_name, row, 0)
        grid.addWidget(QLabel("Наименование:", box), row, 1)
        self.name_edit, self.name_bold, self.name_size = (
            self._text_row(box, grid, row))

        row += 1
        buttons_row = QHBoxLayout()
        self.btn_generate = QPushButton("Сгенерировать", box)
        self.btn_generate.setObjectName("Primary")
        self.btn_generate.setIcon(icon("gear"))
        self.btn_generate.clicked.connect(self._generate)
        buttons_row.addWidget(self.btn_generate)
        self.btn_preview = QPushButton("Предпросмотр", box)
        self.btn_preview.setIcon(icon("search"))
        self.btn_preview.clicked.connect(self._open_preview)
        buttons_row.addWidget(self.btn_preview)
        self.btn_reset = QPushButton("Сброс", box)
        self.btn_reset.setIcon(icon("reset"))
        self.btn_reset.clicked.connect(self._clear_fields)
        buttons_row.addWidget(self.btn_reset)
        buttons_row.addStretch(1)
        grid.addLayout(buttons_row, row, 2, 1, 2)

        return box

    def _show_check(self, parent: QWidget, tip: str) -> QCheckBox:
        check = QCheckBox(parent)
        check.setToolTip(tip)
        check.setFixedWidth(20)
        check.toggled.connect(self._schedule_preview)
        return check


    def _build_manual_group(self, parent: QWidget) -> QWidget:
        box = QGroupBox("Один код вручную", parent)
        layout = QVBoxLayout(box)
        layout.setSpacing(6)
        note = QLabel(
            "Отдельная функция для генерации DataMatrix без файла: вставьте "
            "код маркировки и нажмите Enter или кнопку.", box)
        note.setObjectName("Muted")
        note.setWordWrap(True)
        layout.addWidget(note)
        row = QHBoxLayout()
        self.manual_edit = QLineEdit(box)
        self.manual_edit.setPlaceholderText("вставьте код и нажмите Enter")
        self.manual_edit.returnPressed.connect(self._manual_generate)
        row.addWidget(self.manual_edit, 1)
        button = QPushButton("Сгенерировать DataMatrix", box)
        button.setIcon(icon("grid"))
        button.clicked.connect(self._manual_generate)
        row.addWidget(button)
        layout.addLayout(row)
        return box

    def _date_row(self, parent, grid, row, *, allow_future: bool):
        holder = QHBoxLayout()
        edit = QLineEdit(parent)
        edit.setMaximumWidth(130)
        edit.setPlaceholderText("ММ.ГГГГ")
        edit.textChanged.connect(self._schedule_preview)
        edit.editingFinished.connect(
            lambda: self._validate_and_mark(edit, edit_fmt, allow_future))
        holder.addWidget(edit)
        edit_fmt = QComboBox(parent)
        edit_fmt.addItems(DATE_FORMATS)
        edit_fmt.setMaximumWidth(120)
        edit_fmt.currentTextChanged.connect(self._schedule_preview)
        holder.addWidget(edit_fmt)
        bold = QCheckBox("Жирн.", parent)
        bold.toggled.connect(self._schedule_preview)
        holder.addWidget(bold)
        spin = size_stepper(parent)
        spin.valueChanged.connect(self._schedule_preview)
        holder.addWidget(spin)
        holder.addStretch(1)
        grid.addLayout(holder, row, 2, 1, 2)
        return edit, edit_fmt, bold, spin

    def _text_row(self, parent, grid, row):
        holder = QHBoxLayout()
        edit = QLineEdit(parent)
        edit.textChanged.connect(self._schedule_preview)
        holder.addWidget(edit, 1)
        bold = QCheckBox("Жирн.", parent)
        bold.toggled.connect(self._schedule_preview)
        holder.addWidget(bold)
        spin = size_stepper(parent)
        spin.valueChanged.connect(self._schedule_preview)
        holder.addWidget(spin)
        grid.addLayout(holder, row, 2, 1, 2)
        return edit, bold, spin

    def _build_output_group(self, parent: QWidget) -> QWidget:
        box = QGroupBox("Вывод", parent)
        layout = QVBoxLayout(box)
        layout.setSpacing(10)

        out_row = QHBoxLayout()
        out_row.addWidget(QLabel("Сохранить PDF:", box))
        self.output_edit = QLineEdit(box)
        self.output_edit.setMinimumWidth(160)
        self.output_edit.setMaximumWidth(420)
        self.output_edit.setPlaceholderText("путь подставится автоматически")
        out_row.addWidget(self.output_edit, 1)
        hint_out = QLabel("по умолчанию", box)
        hint_out.setObjectName("Muted")
        out_row.addWidget(hint_out)
        layout.addLayout(out_row)

        self._build_actions(layout, box)

        tpl_box = QVBoxLayout()
        tpl_box.setSpacing(6)
        tpl_row = QHBoxLayout()
        tpl_row.addWidget(QLabel("Шаблон:", box))
        self.profile_combo = QComboBox(box)
        self.profile_combo.addItems(sorted(self._profiles.keys()))
        self.profile_combo.setFixedWidth(200)
        tpl_row.addWidget(self.profile_combo)
        tpl_row.addStretch(1)
        tpl_box.addLayout(tpl_row)

        tpl_buttons = QHBoxLayout()
        tpl_buttons.setSpacing(6)
        btn_apply = QPushButton("Применить", box)
        btn_apply.setIcon(icon("check"))
        btn_apply.setToolTip(
            "Применить шаблон, сохранённый в настройках программы.")
        btn_apply.setStyleSheet("padding: 4px 8px;")
        btn_apply.clicked.connect(self._apply_selected_profile)
        tpl_buttons.addWidget(btn_apply)
        btn_save = QPushButton("В настройки", box)
        btn_save.setIcon(icon("save"))
        btn_save.setToolTip(
            "Сохранить текущие поля как шаблон в конфиг программы "
            "(DCTools_config.json).")
        btn_save.setStyleSheet("padding: 4px 8px;")
        btn_save.clicked.connect(self._save_profile)
        tpl_buttons.addWidget(btn_save)
        btn_load = QPushButton("Из файла…", box)
        btn_load.setIcon(icon("load"))
        btn_load.setToolTip(
            "Импортировать шаблон из внешнего JSON-файла и добавить в список.")
        btn_load.setStyleSheet("padding: 4px 8px;")
        btn_load.clicked.connect(self._load_profile_from_file)
        tpl_buttons.addWidget(btn_load)
        btn_delete = QPushButton("Удалить", box)
        btn_delete.setIcon(icon("trash"))
        btn_delete.setToolTip("Удалить выбранный шаблон из настроек программы.")
        btn_delete.setStyleSheet("padding: 4px 8px;")
        btn_delete.clicked.connect(self._delete_profile)
        tpl_buttons.addWidget(btn_delete)
        tpl_buttons.addStretch(1)
        tpl_box.addLayout(tpl_buttons)
        layout.addLayout(tpl_box)
        return box

    def _build_actions(self, container: QVBoxLayout, parent: QWidget) -> None:
        actions = QHBoxLayout()
        actions.setSpacing(6)

        def add(text: str, slot, object_name: str = "",
                icon_name: str = "") -> QPushButton:
            btn = QPushButton(text, parent)
            btn.setStyleSheet("padding: 5px 9px;")
            if object_name:
                btn.setObjectName(object_name)
            if icon_name:
                btn.setIcon(icon(icon_name))
            btn.clicked.connect(slot)
            actions.addWidget(btn)
            return btn

        add("Экспорт PNG", self._export_png, "", "image")
        add("Открыть PDF", self._open_pdf, "", "doc")
        add("Открыть папку", self._open_folder, "", "folder")
        add("Проверка", self._check_codes, "", "check")
        add("Отчёт", self._batch_report, "", "bars")
        add("Помощь", self._show_help, "", "help")
        actions.addStretch(1)
        container.addLayout(actions)

    def _load_settings(self) -> None:
        values = self.settings.dm_defaults()
        self._refresh_sizes()
        self.size_combo.setCurrentText(values.get("dm_label_size") or "25 × 25")
        self.code_pos_combo.setCurrentText(values.get("dm_code_pos") or "По центру")
        self.show_date.setChecked(bool(values.get("dm_show_date", True)))
        self.show_expiry.setChecked(bool(values.get("dm_show_expiry", True)))
        self.show_batch.setChecked(bool(values.get("dm_show_batch", True)))
        self.show_code.setChecked(bool(values.get("dm_show_code", True)))
        self.show_name.setChecked(bool(values.get("dm_show_name", True)))
        self.code_bold.setChecked(bool(values.get("dm_bold_code", False)))
        self.date_fmt.setCurrentText(values.get("dm_date_format") or DATE_FORMATS[0])
        self.expiry_fmt.setCurrentText(values.get("dm_expiry_format") or DATE_FORMATS[0])
        for widget, key in (
            (self.name_bold, "dm_bold_name"),
            (self.date_bold, "dm_bold_date"),
            (self.expiry_bold, "dm_bold_expiry"),
            (self.batch_bold, "dm_bold_batch"),
        ):
            widget.setChecked(bool(values.get(key, False)))
        for widget, key in (
            (self.name_size, "dm_size_name"),
            (self.date_size, "dm_size_date"),
            (self.expiry_size, "dm_size_expiry"),
            (self.batch_size, "dm_size_batch"),
            (self.code_size, "dm_size_code"),
        ):
            try:
                widget.setValue(int(float(values.get(key) or 0)))
            except (TypeError, ValueError):
                widget.setValue(0)
        self._schedule_preview(0)

    def _current_values(self) -> dict:
        def size_of(spin: QSpinBox) -> str:
            return "" if spin.value() <= 0 else str(spin.value())

        return {
            "dm_label_size": self.size_combo.currentText().strip(),
            "dm_code_pos": self.code_pos_combo.currentText(),
            "dm_show_date": self.show_date.isChecked(),
            "dm_show_expiry": self.show_expiry.isChecked(),
            "dm_show_batch": self.show_batch.isChecked(),
            "dm_show_code": self.show_code.isChecked(),
            "dm_show_name": self.show_name.isChecked(),
            "dm_show_short": False,
            "dm_bold_name": self.name_bold.isChecked(),
            "dm_bold_date": self.date_bold.isChecked(),
            "dm_bold_expiry": self.expiry_bold.isChecked(),
            "dm_bold_batch": self.batch_bold.isChecked(),
            "dm_bold_code": self.code_bold.isChecked(),
            "dm_size_name": size_of(self.name_size),
            "dm_size_date": size_of(self.date_size),
            "dm_size_expiry": size_of(self.expiry_size),
            "dm_size_batch": size_of(self.batch_size),
            "dm_size_code": size_of(self.code_size),
            "dm_date_format": self.date_fmt.currentText(),
            "dm_expiry_format": self.expiry_fmt.currentText(),
        }

    def save_settings(self) -> None:
        self.settings.store_dm(self._current_values())

    def _refresh_sizes(self) -> None:
        current = self.size_combo.currentText()
        sizes = sizes_for_group("")
        self.size_combo.blockSignals(True)
        self.size_combo.clear()
        self.size_combo.addItems(sizes)
        self.size_combo.setCurrentText(current if current in sizes else sizes[0])
        self.size_combo.blockSignals(False)

    def _set_status(self, text: str) -> None:
        self.status_label.setText(text)

    def _validate_and_mark(self, edit: QLineEdit, fmt: QComboBox,
                           allow_future: bool) -> bool:
        reason = validate_date_text(
            edit.text(), fmt.currentText(), allow_future=allow_future)
        edit.setProperty("error", bool(reason))
        edit.style().unpolish(edit)
        edit.style().polish(edit)
        label = self.date_error if edit is self.date_edit else self.expiry_error
        label.setText(reason or "")
        return reason is None

    def _validate_dates(self) -> str | None:
        problems = []
        if not self._validate_and_mark(self.date_edit, self.date_fmt, False):
            problems.append(self.date_error.text())
        if not self._validate_and_mark(self.expiry_edit, self.expiry_fmt, True):
            problems.append(self.expiry_error.text())
        return "; ".join(p for p in problems if p) or None

    def _pick_files(self) -> None:
        files, _ = QFileDialog.getOpenFileNames(
            self, "Выберите файлы с кодами", str(self._initial_dir()),
            "CSV, TXT и PDF (*.csv *.txt *.pdf);;CSV и TXT (*.csv *.txt);;"
            "PDF (*.pdf);;Все файлы (*.*)",
        )
        if not files:
            return
        self._set_files([Path(f) for f in files])
        self.settings.remember_dir(str(Path(files[0]).parent))

    def _pick_folder(self) -> None:
        folder = QFileDialog.getExistingDirectory(
            self, "Выберите папку с файлами", str(self._initial_dir()))
        if not folder:
            return
        base = Path(folder)
        files = sorted(
            p for p in base.iterdir()
            if p.is_file() and p.suffix.lower() in (".csv", ".txt", ".pdf")
        )
        if not files:
            QMessageBox.information(
                self, "Папка", "В папке нет CSV, TXT или PDF файлов.")
            return
        self._set_files(files)
        self.settings.remember_dir(folder)

    def _initial_dir(self) -> Path:
        last = self.settings.get("last_dir") or self.settings.get("last_output_dir")
        if isinstance(last, str) and Path(last).is_dir():
            return Path(last)
        return Path.home()

    def dragEnterEvent(self, event: QDragEnterEvent) -> None:
        if event.mimeData().hasUrls():
            event.acceptProposedAction()

    def dropEvent(self, event: QDropEvent) -> None:
        paths = [Path(url.toLocalFile()) for url in event.mimeData().urls()]
        files = [p for p in paths
                 if p.is_file() and p.suffix.lower() in (".csv", ".txt", ".pdf")]
        folders = [p for p in paths if p.is_dir()]
        if len(paths) == 1 and folders:
            base = folders[0]
            files = sorted(
                p for p in base.iterdir()
                if p.is_file() and p.suffix.lower() in (".csv", ".txt", ".pdf"))
        if files:
            self._set_files(files)
            event.acceptProposedAction()

    def _set_files(self, files: list[Path]) -> None:
        self._files = files
        self.file_edit.setText(
            str(files[0]) if len(files) == 1 else f"{files[0]} (+{len(files) - 1})")
        self.file_edit.setCursorPosition(0)
        self._sync_default_output(files[0])
        self._schedule_preview(0)

    def _sync_default_output(self, source: Path | None) -> None:
        current = self.output_edit.text().strip()
        if not current or current == self._auto_output:
            self._auto_output = str(self._default_output(source))
            self.output_edit.setText(self._auto_output)
            self.output_edit.setCursorPosition(0)

    def _default_output(self, source: Path | None) -> Path:
        try:
            size_w, size_h = parse_label_size(self.size_combo.currentText())
            size_part = f"{size_w:g}x{size_h:g}"
        except ValueError:
            size_part = ""
        base = self._sanitize(self.name_edit.text().strip()) or (
            source.stem if source is not None else "")
        if base:
            parts = [base] + ([size_part] if size_part else [])
            name = " ".join(parts) + "_этикетки.pdf"
        elif size_part:
            name = f"этикетки {size_part}.pdf"
        else:
            name = "этикетки.pdf"
        folder = source.parent if source is not None else self._default_folder()
        return folder / name

    def _output_path(self) -> Path:
        text = self.output_edit.text().strip()
        if text:
            return Path(text)
        target = self._default_output(self._files[0] if self._files else None)
        self._auto_output = str(target)
        self.output_edit.setText(self._auto_output)
        self.output_edit.setCursorPosition(0)
        return target

    @staticmethod
    def _default_folder() -> Path:
        docs = Path.home() / "Documents"
        return docs if docs.is_dir() else Path.home()

    @staticmethod
    def _sanitize(value: str, limit: int = 60) -> str:
        cleaned = "".join(
            ch if ch not in '\\/:*?"<>|' else " " for ch in value)
        return " ".join(cleaned.split())[:limit].strip()

    def _codes_text(self) -> str:
        parts: list[str] = []
        for path in self._files:
            try:
                if path.suffix.lower() == ".pdf":
                    stat = path.stat()
                    key = (str(path), stat.st_size, stat.st_mtime_ns)
                    if key not in self._pdf_cache:
                        self._pdf_cache[key] = "\n".join(decode_pdf_codes(path))
                    text = self._pdf_cache[key]
                else:
                    text = path.read_text(
                        encoding="utf-8-sig", errors="replace").rstrip("\r\n")
            except OSError as exc:
                raise RuntimeError(f"Не удалось прочитать {path.name}: {exc}") from exc
            if text:
                parts.append(text)
        if not parts and self._manual_code:
            parts.append(self._manual_code)
        return "\n".join(parts)

    def _params(self) -> dict:
        try:
            size_w, size_h = parse_label_size(self.size_combo.currentText())
        except ValueError:
            size_w, size_h = 25.0, 25.0

        def size_of(spin: QSpinBox) -> float | None:
            return float(spin.value()) if spin.value() > 0 else None

        return {
            "size_w": size_w,
            "size_h": size_h,
            "production_date": self.date_edit.text().strip(),
            "expiry": self.expiry_edit.text().strip(),
            "batch": self.batch_edit.text().strip(),
            "name": self.name_edit.text().strip(),
            "show_date": self.show_date.isChecked(),
            "show_expiry": self.show_expiry.isChecked(),
            "show_batch": self.show_batch.isChecked(),
            "show_code": self.show_code.isChecked(),
            "show_name": self.show_name.isChecked(),
            "use_short": False,
            "code_pos": {"По центру": "center", "Слева": "left",
                         "Справа": "right"}.get(
                             self.code_pos_combo.currentText(), "center"),
            "bold_name": self.name_bold.isChecked(),
            "bold_date": self.date_bold.isChecked(),
            "bold_expiry": self.expiry_bold.isChecked(),
            "bold_batch": self.batch_bold.isChecked(),
            "bold_code": self.code_bold.isChecked(),
            "size_name": size_of(self.name_size),
            "size_date": size_of(self.date_size),
            "size_expiry": size_of(self.expiry_size),
            "size_batch": size_of(self.batch_size),
            "size_code": size_of(self.code_size),
        }

    @staticmethod
    def _pdf_kwargs(params: dict) -> dict:
        return dict(
            heading=params.get("name", "") if params.get("show_name", True) else "",
            production_date=params["production_date"],
            expiry=params["expiry"],
            batch=params["batch"],
            show_date=params["show_date"],
            show_expiry=params["show_expiry"],
            show_batch=params["show_batch"],
            show_code=params["show_code"],
            use_short=params.get("use_short", False),
            code_pos=params.get("code_pos", "center"),
            scale=4,
            bold_name=params.get("bold_name", False),
            bold_date=params.get("bold_date", False),
            bold_expiry=params.get("bold_expiry", False),
            bold_batch=params.get("bold_batch", False),
            bold_code=params.get("bold_code", False),
            size_name=params.get("size_name"),
            size_date=params.get("size_date"),
            size_expiry=params.get("size_expiry"),
            size_batch=params.get("size_batch"),
            size_code=params.get("size_code"),
        )

    def _schedule_preview(self, *_args) -> None:
        self._preview_timer.start()

    def _render_live_preview(self) -> None:
        try:
            csv_text = self._codes_text()
        except RuntimeError:
            csv_text = ""
        if not csv_text.strip():
            self.preview.clear_source()
            self.preview.setText("Загрузите файл с кодами")
            return
        self._start_preview(csv_text)

    def _start_preview(self, csv_text: str) -> None:
        params = self._params()
        scale = max(self.preview.width(), 320)

        def work(_thread: FnThread):
            codes = parse_csv_codes(csv_text)
            if not codes:
                raise RuntimeError("В коде нет данных для этикетки")
            with tempfile.TemporaryDirectory() as td:
                tmp_pdf = Path(td) / "live.pdf"
                pages, err, saved = generate_label_pdf(
                    codes[0], tmp_pdf,
                    label_w_mm=params["size_w"],
                    label_h_mm=params["size_h"],
                    **self._pdf_kwargs(params),
                )
                if pages == 0 or saved is None:
                    raise RuntimeError(err or "Не удалось построить макет")
                import pymupdf
                with pymupdf.open(str(saved)) as doc:
                    page = doc[0]
                    zoom = scale / page.rect.width
                    pix = page.get_pixmap(
                        matrix=pymupdf.Matrix(zoom, zoom), alpha=False)
                    return Image.frombytes(
                        "RGB", (pix.width, pix.height), pix.samples)

        self._run_task(work, self._on_live_preview, self._on_live_error)

    def _on_live_preview(self, image) -> None:
        if image is None:
            return
        self.preview.set_source(pil_to_pixmap(image))

    def _on_live_error(self, message: str) -> None:
        self.preview.clear_source()
        self.preview.setText("Предпросмотр недоступен")
        self._set_status(message)

    def _run_task(self, work, on_done, on_error) -> FnThread:
        thread = FnThread(work, self)
        thread.done.connect(on_done)
        thread.failed.connect(on_error)
        self._threads = [t for t in self._threads if t.isRunning()]
        self._threads.append(thread)
        thread.start()
        return thread

    def _generate(self) -> None:
        if self._busy:
            self._set_status("Дождитесь завершения текущей операции")
            return
        if getattr(self, "no_dm", None) is not None and self.no_dm.isChecked():
            self._text_label()
            return
        out_path = self._output_path()
        if not self._files and not self._manual_code:
            self._warn("Не выбран ни один файл с кодами")
            return
        bad = self._validate_dates()
        if bad:
            self._warn(f"Неверная дата: {bad}")
            return
        try:
            params = self._params()
        except ValueError:
            self._warn("Выберите корректный размер этикетки")
            return
        if params["size_w"] <= 0 or params["size_h"] <= 0:
            self._warn("Некорректный размер этикетки")
            return

        try:
            csv_text = self._codes_text()
        except RuntimeError as exc:
            self._warn(str(exc))
            return
        total = len(parse_csv_codes(csv_text))
        if total == 0:
            self._warn("В выбранных файлах нет кодов")
            return

        self.save_settings()
        self._set_busy(True, f"Генерация ({total} кодов)...")
        self.progress.setRange(0, 100)
        self.progress.setValue(0)
        target = Path(out_path)
        cancel = threading.Event()

        def work(thread: FnThread):
            pages, err, saved = generate_label_pdf(
                csv_text, target,
                label_w_mm=params["size_w"],
                label_h_mm=params["size_h"],
                **self._pdf_kwargs(params),
                progress_cb=lambda done, tot: thread.report(done, tot),
                cancel_event=cancel,
            )
            return {"pages": pages, "err": err or "", "path": saved or target}

        thread = self._run_task(work, self._on_generated, self._on_generate_error)
        thread.progress.connect(self._on_progress)

    def _on_progress(self, done: int, total: int) -> None:
        percent = int(done * 100 / total) if total else 0
        self.progress.setValue(percent)
        self.progress.setFormat(f"{done} из {total}")

    def _on_generated(self, result: dict) -> None:
        self._set_busy(False)
        if result.get("pages"):
            self.progress.setValue(100)
            self._set_status(f"Готово: {result['pages']} этикеток → {result['path']}")
        else:
            self._set_status(f"Ошибка: {result.get('err') or 'не удалось создать PDF'}")
            self.progress.setValue(0)

    def _on_generate_error(self, message: str) -> None:
        self._set_busy(False)
        self.progress.setValue(0)
        self._set_status(f"Ошибка: {message}")

    def _set_busy(self, busy: bool, status: str | None = None) -> None:
        self._busy = busy
        self.btn_generate.setEnabled(not busy)
        if status:
            self._set_status(status)

    def _warn(self, message: str) -> None:
        QMessageBox.warning(self, "Ошибка", message)

    def _open_preview(self) -> None:
        try:
            csv_text = self._codes_text()
        except RuntimeError as exc:
            self._warn(str(exc))
            return
        codes = parse_csv_codes(csv_text)[:30]
        if not codes:
            self._warn("В выбранных файлах нет кодов")
            return
        params = self._params()

        dialog = QDialog(self)
        dialog.setWindowTitle("Предпросмотр этикеток")
        dialog.resize(520, 760)
        lay = QVBoxLayout(dialog)
        info = QLabel("Предпросмотр (до 30 этикеток) по текущим настройкам.",
                      dialog)
        info.setObjectName("Muted")
        lay.addWidget(info)
        scroll = QScrollArea(dialog)
        scroll.setWidgetResizable(True)
        label = QLabel("Генерация…", scroll)
        label.setAlignment(Qt.AlignmentFlag.AlignTop | Qt.AlignmentFlag.AlignHCenter)
        scroll.setWidget(label)
        lay.addWidget(scroll, 1)
        close_row = QHBoxLayout()
        close_row.addStretch(1)
        btn_close = QPushButton("Закрыть", dialog)
        btn_close.setIcon(icon("cross"))
        btn_close.clicked.connect(dialog.accept)
        close_row.addWidget(btn_close)
        lay.addLayout(close_row)

        def work(_thread: FnThread):
            with tempfile.TemporaryDirectory() as td:
                tmp_pdf = Path(td) / "preview.pdf"
                pages, err, saved = generate_label_pdf(
                    "\n".join(codes), tmp_pdf,
                    label_w_mm=params["size_w"],
                    label_h_mm=params["size_h"],
                    **self._pdf_kwargs(params),
                )
                if pages == 0 or saved is None:
                    raise RuntimeError(err or "Не удалось построить предпросмотр")
                import pymupdf
                images = []
                with pymupdf.open(str(saved)) as doc:
                    for page in doc:
                        zoom = 380 / page.rect.width
                        pix = page.get_pixmap(
                            matrix=pymupdf.Matrix(zoom, zoom), alpha=False)
                        images.append(Image.frombytes(
                            "RGB", (pix.width, pix.height), pix.samples))
            gap = 8
            width = max(im.width for im in images) + 40
            height = sum(im.height for im in images) + gap * len(images) + 20
            combined = Image.new("RGB", (width, height), "#f0f0f0")
            y = 10
            for im in images:
                combined.paste(im, (20, y))
                y += im.height + gap
            return combined

        def on_done(image) -> None:
            label.setPixmap(pil_to_pixmap(image))

        def on_error(message: str) -> None:
            label.setText(f"Ошибка: {message}")

        self._run_task(work, on_done, on_error)
        dialog.exec()

    def _print(self) -> None:
        try:
            csv_text = self._codes_text()
        except RuntimeError as exc:
            self._warn(str(exc))
            return
        if not parse_csv_codes(csv_text):
            self._warn("В выбранных файлах нет кодов")
            return
        printer, error = choose_printer_windows()
        if error:
            self._warn(error)
            return
        if not printer:
            return
        params = self._params()
        self._set_busy(True, "Подготовка печати...")

        def work(_thread: FnThread):
            tmp_pdf = Path(tempfile.gettempdir()) / "dctools_print.pdf"
            pages, err, saved = generate_label_pdf(
                csv_text, tmp_pdf,
                label_w_mm=params["size_w"],
                label_h_mm=params["size_h"],
                **self._pdf_kwargs(params),
            )
            if pages == 0 or saved is None:
                raise RuntimeError(err or "Не удалось построить PDF для печати")
            return str(saved)

        def on_done(path: str) -> None:
            self._set_busy(False)
            error_text = print_pdf_windows(Path(path), printer)
            self._set_status(error_text or "Отправлено на печать")

        self._run_task(work, on_done, self._on_generate_error)

    def _text_label(self) -> None:
        params = self._params()
        target = self._output_path()
        self._set_busy(True, "Генерация этикетки без DataMatrix...")

        def work(_thread: FnThread):
            pages, err, saved = generate_ean_label_pdf(
                target,
                label_w_mm=params["size_w"],
                label_h_mm=params["size_h"],
                gtin="",
                name=params["name"] if params["show_name"] else "",
                production_date=params["production_date"] if params["show_date"] else "",
                expiry=params["expiry"] if params["show_expiry"] else "",
                batch=params["batch"] if params["show_batch"] else "",
                heading="",
                bold_name=params["bold_name"],
                bold_date=params["bold_date"],
                bold_expiry=params["bold_expiry"],
                bold_batch=params["bold_batch"],
                size_name=params["size_name"],
                size_date=params["size_date"],
                size_expiry=params["size_expiry"],
                size_batch=params["size_batch"],
            )
            if pages == 0 or saved is None:
                raise RuntimeError(err or "Не удалось создать этикетку")
            return str(saved)

        def on_done(path: str) -> None:
            self._set_busy(False)
            self._set_status(f"Этикетка без DataMatrix: {path}")

        self._run_task(work, on_done, self._on_generate_error)

    def _export_png(self) -> None:
        try:
            csv_text = self._codes_text()
        except RuntimeError as exc:
            self._warn(str(exc))
            return
        if not parse_csv_codes(csv_text):
            self._warn("В выбранных файлах нет кодов")
            return
        folder = QFileDialog.getExistingDirectory(
            self, "Папка для PNG", str(self._initial_dir()))
        if not folder:
            return
        params = self._params()
        self._set_busy(True, "Экспорт PNG...")

        def work(_thread: FnThread):
            saved, err = export_labels_png(
                csv_text, Path(folder),
                label_w_mm=params["size_w"],
                label_h_mm=params["size_h"],
                **self._pdf_kwargs(params),
            )
            if not saved:
                raise RuntimeError(err or "Не удалось экспортировать PNG")
            return f"{folder} ({saved} шт.)"

        def on_done(text: str) -> None:
            self._set_busy(False)
            self._set_status(f"PNG сохранены: {text}")

        self._run_task(work, on_done, self._on_generate_error)

    def _resolve_pdf(self) -> Path | None:
        text = self.output_edit.text().strip()
        if not text:
            return None
        path = Path(text)
        return path if path.is_file() else None

    def _open_pdf(self) -> None:
        path = self._resolve_pdf()
        if path is None:
            self._warn("PDF ещё не создан — сначала сгенерируйте этикетки")
            return
        import os
        os.startfile(str(path))  # noqa: S606

    def _open_folder(self) -> None:
        path = self._resolve_pdf()
        folder = None
        if path is not None:
            folder = path.parent
        elif self._files:
            folder = self._files[0].parent
        if folder is None or not folder.is_dir():
            self._warn("Папка с результатом не найдена")
            return
        import os
        os.startfile(str(folder))  # noqa: S606

    def _check_codes(self) -> None:
        try:
            csv_text = self._codes_text()
        except RuntimeError as exc:
            self._warn(str(exc))
            return
        codes = parse_csv_codes(csv_text)
        if not codes:
            QMessageBox.information(self, "Проверка кодов",
                                    "В выбранных файлах нет кодов.")
            return
        report = validate_codes(codes)
        bad = [item for item in report if item["problems"]]
        duplicates = sum(1 for item in report if item["is_duplicate"])
        lines = [
            f"Всего кодов: {len(codes)}",
            f"Корректных: {len(codes) - len(bad)}",
            f"С замечаниями: {len(bad)}",
            f"Дубликатов: {duplicates}",
        ]
        if bad:
            lines.append("")
            lines.append("Первые замечания:")
            for item in bad[:10]:
                lines.append(f"  {item['index']}. {', '.join(item['problems'])}")
        QMessageBox.information(self, "Проверка кодов", "\n".join(lines))

    def _batch_report(self) -> None:
        try:
            csv_text = self._codes_text()
        except RuntimeError as exc:
            self._warn(str(exc))
            return
        codes = parse_csv_codes(csv_text)
        if not codes:
            QMessageBox.information(self, "Отчёт", "В выбранных файлах нет кодов.")
            return
        unique = len(set(codes))
        QMessageBox.information(
            self, "Отчёт о партии",
            f"Всего кодов: {len(codes)}\n"
            f"Уникальных: {unique}\n"
            f"Дубликатов: {len(codes) - unique}",
        )

    def _manual_generate(self) -> None:
        code = self.manual_edit.text().strip()
        if not code:
            self._warn("Введите код маркировки в поле «Один код вручную».")
            return
        self._manual_code = code
        self._set_status("Код принят — макет обновляется")
        self._start_preview(code)

    def _clear_fields(self) -> None:
        for edit in (self.date_edit, self.expiry_edit, self.batch_edit,
                     self.name_edit, self.manual_edit):
            edit.clear()
        self._manual_code = ""
        self._set_status("Поля очищены")
        self._schedule_preview()

    def _show_help(self) -> None:
        QMessageBox.information(
            self, "Что делают кнопки",
            "Сгенерировать — собрать PDF с этикетками из выбранных CSV/PDF.\n"
            "Предпросмотр — показать до 30 этикеток по текущим настройкам.\n"
            "Печать — построить PDF и открыть диалог принтера.\n"
            "Этикетка без ДМ — текстовый макет без DataMatrix.\n"
            "Экспорт PNG — сохранить каждую этикетку отдельным PNG.\n"
            "Открыть PDF / папку — открыть результат.\n"
            "Проверка — проверить структуру кодов и дубликаты.\n"
            "Отчёт — краткая сводка по партии.\n"
            "Сброс — очистить текстовые поля.",
        )

    def _apply_selected_profile(self) -> None:
        name = self.profile_combo.currentText().strip()
        profile = self._profiles.get(name)
        if not isinstance(profile, dict):
            return
        if profile.get("label_size"):
            self.size_combo.setCurrentText(str(profile["label_size"]))
        if profile.get("code_pos"):
            self.code_pos_combo.setCurrentText(str(profile["code_pos"]))
        for key, cb in (
            ("show_date", self.show_date), ("show_expiry", self.show_expiry),
            ("show_batch", self.show_batch), ("show_code", self.show_code),
            ("show_name", self.show_name),
            ("bold_name", self.name_bold), ("bold_date", self.date_bold),
            ("bold_expiry", self.expiry_bold), ("bold_batch", self.batch_bold),
            ("bold_code", self.code_bold),
        ):
            if key in profile:
                cb.setChecked(bool(profile[key]))
        for key, edit in (
            ("name", self.name_edit), ("date", self.date_edit),
            ("expiry", self.expiry_edit), ("batch", self.batch_edit),
        ):
            if isinstance(profile.get(key), str):
                edit.setText(profile[key])
        for key, combo in (
            ("date_format", self.date_fmt), ("expiry_format", self.expiry_fmt),
        ):
            if isinstance(profile.get(key), str):
                combo.setCurrentText(profile[key])
        self._schedule_preview()
        self._set_status(f"Применён шаблон «{name}»")

    def _save_profile(self) -> None:
        name, ok = QInputDialog.getText(
            self, "Сохранить шаблон", "Название шаблона:")
        name = name.strip()
        if not ok or not name:
            return
        values = self._current_values()
        profile = {
            "label_size": values["dm_label_size"],
            "code_pos": values["dm_code_pos"],
            "show_date": values["dm_show_date"],
            "show_expiry": values["dm_show_expiry"],
            "show_batch": values["dm_show_batch"],
            "show_code": values["dm_show_code"],
            "show_name": values["dm_show_name"],
            "show_short": False,
            "name": self.name_edit.text(),
            "date": self.date_edit.text(),
            "expiry": self.expiry_edit.text(),
            "batch": self.batch_edit.text(),
            "date_format": values["dm_date_format"],
            "expiry_format": values["dm_expiry_format"],
            "bold_name": values["dm_bold_name"],
            "bold_date": values["dm_bold_date"],
            "bold_expiry": values["dm_bold_expiry"],
            "bold_batch": values["dm_bold_batch"],
            "bold_code": values["dm_bold_code"],
            "size_name": values["dm_size_name"],
            "size_date": values["dm_size_date"],
            "size_expiry": values["dm_size_expiry"],
            "size_batch": values["dm_size_batch"],
            "size_code": values["dm_size_code"],
        }
        self._profiles[name] = profile
        self.settings.store({"profiles": self._profiles})
        self._refresh_profiles()
        self._set_status(f"Шаблон «{name}» сохранён")

    def _load_profile_from_file(self) -> None:
        path, _ = QFileDialog.getOpenFileName(
            self, "Загрузить шаблон", str(self._initial_dir()),
            "JSON (*.json)")
        if not path:
            return
        import json
        try:
            with open(path, "r", encoding="utf-8") as fh:
                data = json.load(fh)
        except (OSError, ValueError) as exc:
            self._warn(f"Не удалось прочитать шаблон: {exc}")
            return
        if not isinstance(data, dict):
            self._warn("Файл шаблона повреждён")
            return
        name = Path(path).stem
        self._profiles[name] = data
        self.settings.store({"profiles": self._profiles})
        self._refresh_profiles()
        self.profile_combo.setCurrentText(name)
        self._apply_selected_profile()

    def _delete_profile(self) -> None:
        name = self.profile_combo.currentText().strip()
        if not name or name not in self._profiles:
            QMessageBox.information(
                self, "Шаблоны", "Выберите шаблон из списка, чтобы удалить его.")
            return
        self._profiles.pop(name, None)
        self.settings.store({"profiles": self._profiles})
        self._refresh_profiles()
        self._set_status(f"Шаблон «{name}» удалён из настроек")

    def _refresh_profiles(self) -> None:
        current = self.profile_combo.currentText()
        self.profile_combo.blockSignals(True)
        self.profile_combo.clear()
        self.profile_combo.addItems(sorted(self._profiles.keys()))
        if current:
            self.profile_combo.setCurrentText(current)
        self.profile_combo.blockSignals(False)
