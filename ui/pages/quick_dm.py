"""Qt-версия вкладки «Быстрый DataMatrix»."""
from __future__ import annotations

import subprocess
import tempfile
from pathlib import Path

from PIL import Image
from PySide6.QtCore import Qt
from PySide6.QtGui import QPixmap
from PySide6.QtWidgets import (
    QFileDialog,
    QFrame,
    QHBoxLayout,
    QLabel,
    QMessageBox,
    QPlainTextEdit,
    QPushButton,
    QScrollArea,
    QVBoxLayout,
    QWidget,
)

from converter import (
    add_dm_quiet_zone,
    find_zint_exe,
    gs1data_to_zint_from_short,
    validate_code_structure,
)
from ui.icons import icon
from ui.logbus import log_event
from ui.tasks import FnThread


def clean_code(raw: str) -> str:
    code = raw.strip()
    return (code.replace("\u29f8", "\x1d")
                .replace("<GS>", "\x1d")
                .replace("<>", "\x1d"))


def is_short_code(code: str) -> bool:
    text = code.strip()
    if not text.startswith("01") or len(text) < 19:
        return False
    gtin = text[2:16]
    if not gtin.isdigit() or len(gtin) != 14:
        return False
    rest = text[16:]
    if not rest.startswith("21"):
        return False
    serial = rest[2:]
    if not serial or "\x1d" in serial:
        return False
    return not (serial.startswith("91") or serial.startswith("92"))


class QuickDmPage(QWidget):
    def __init__(self, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self._pixmap: QPixmap | None = None
        self._image: Image.Image | None = None
        self._busy = False
        self._threads: list[FnThread] = []
        self._build_ui()

    def _build_ui(self) -> None:
        layout = QVBoxLayout(self)
        layout.setContentsMargins(0, 0, 0, 0)
        layout.setSpacing(10)

        intro = QLabel(
            "Вставьте один код маркировки («Честный знак») — программа проверит "
            "структуру и покажет DataMatrix 25×25 мм в полном размере (читается "
            "при наведении телефона).\n"
            "Сканер в клавиатурном режиме: введите код и нажмите Enter.",
            self,
        )
        intro.setWordWrap(True)
        intro.setObjectName("Muted")
        layout.addWidget(intro)

        card = QFrame(self)
        card.setObjectName("Card")
        body = QVBoxLayout(card)
        body.setContentsMargins(16, 14, 16, 14)
        body.setSpacing(8)

        body.addWidget(QLabel("Код маркировки:", card))
        self.code_edit = QPlainTextEdit(card)
        self.code_edit.setPlaceholderText("вставьте код сюда")
        self.code_edit.setFixedHeight(92)
        self.code_edit.textChanged.connect(self._on_text_changed)
        self.code_edit.installEventFilter(self)
        body.addWidget(self.code_edit)

        buttons = QHBoxLayout()
        self.check_button = QPushButton("Проверить", card)
        self.check_button.setIcon(icon("check"))
        self.check_button.setObjectName("Primary")
        self.check_button.clicked.connect(self._generate)
        buttons.addWidget(self.check_button)
        clear = QPushButton("Очистить", card)
        clear.setIcon(icon("erase"))
        clear.clicked.connect(self._clear)
        buttons.addWidget(clear)
        self.save_button = QPushButton("Сохранить PNG", card)
        self.save_button.setIcon(icon("image"))
        self.save_button.setEnabled(False)
        self.save_button.clicked.connect(self._save_png)
        buttons.addWidget(self.save_button)
        buttons.addStretch(1)
        body.addLayout(buttons)

        self.status_label = QLabel(
            "Вставьте код маркировки и нажмите «Проверить»", card)
        self.status_label.setWordWrap(True)
        body.addWidget(self.status_label)

        layout.addWidget(card)

        preview_card = QFrame(self)
        preview_card.setObjectName("Card")
        preview_layout = QVBoxLayout(preview_card)
        preview_layout.setContentsMargins(10, 10, 10, 10)
        self.scroll = QScrollArea(preview_card)
        self.scroll.setWidgetResizable(False)
        self.scroll.setAlignment(Qt.AlignmentFlag.AlignCenter)
        self.image_label = QLabel(preview_card)
        self.image_label.setAlignment(Qt.AlignmentFlag.AlignCenter)
        self.image_label.setText("DataMatrix появится здесь")
        self.image_label.setStyleSheet(
            "background: #ffffff; color: #9aa1ac; border-radius: 8px;")
        self.scroll.setWidget(self.image_label)
        preview_layout.addWidget(self.scroll)
        layout.addWidget(preview_card, 1)

    def eventFilter(self, obj, event):  # noqa: N802
        if obj is self.code_edit and event.type() == event.Type.KeyPress:
            key = event.key()
            if key in (Qt.Key.Key_Return, Qt.Key.Key_Enter):
                if event.modifiers() & Qt.KeyboardModifier.ShiftModifier:
                    return False
                self._generate()
                return True
        return super().eventFilter(obj, event)

    def _code(self) -> str:
        text = self.code_edit.toPlainText()
        return clean_code(text.splitlines()[0]) if text.splitlines() else ""

    def _on_text_changed(self) -> None:
        self._pixmap = None
        self.image_label.clear()
        self.image_label.setText("DataMatrix появится здесь")
        self.save_button.setEnabled(False)
        code = self._code()
        if not code:
            self.status_label.setText(
                "Вставьте код маркировки и нажмите «Проверить»")
            return
        problems = validate_code_structure(code)
        if problems and not is_short_code(code):
            self.status_label.setText(
                "⚠ Неверный код: " + "; ".join(problems)
                + " — нажмите «Проверить» для подробностей")
        else:
            self.status_label.setText(
                "✓ Структура кода корректна. Нажмите «Проверить» для DataMatrix.")

    def _generate(self) -> None:
        if self._busy:
            return
        code = self._code()
        if not code:
            self.status_label.setText("Пустой код. Вставьте код маркировки.")
            return
        problems = validate_code_structure(code)
        short = is_short_code(code)
        if problems and not short:
            self.status_label.setText(
                "Код не прошёл проверку: " + "; ".join(problems))
        else:
            self.status_label.setText(
                "Код корректен. Генерирую DataMatrix…")
        self._busy = True
        self.check_button.setEnabled(False)

        def work(_thread: FnThread):
            zint_exe = find_zint_exe()
            if zint_exe is None:
                raise RuntimeError("Не найден zint.exe")
            zint_data = gs1data_to_zint_from_short(code)
            with tempfile.TemporaryDirectory() as td:
                png_path = Path(td) / "quick.png"
                proc = subprocess.run(
                    [str(zint_exe), "-b", "DATAMATRIX", "--gs1", "--gssep",
                     "--square", "--scale=10", "-d", zint_data,
                     "-o", str(png_path)],
                    capture_output=True, text=True, timeout=30,
                    creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
                )
                if proc.returncode != 0 or not png_path.exists():
                    raise RuntimeError("Ошибка генерации DataMatrix")
                add_dm_quiet_zone(png_path, 10)
                return Image.open(str(png_path)).convert("RGBA").copy()

        thread = FnThread(work, self)
        thread.done.connect(self._on_image)
        thread.failed.connect(self._on_error)
        self._threads = [t for t in self._threads if t.isRunning()]
        self._threads.append(thread)
        thread.start()

    def _on_image(self, image: Image.Image) -> None:
        self._busy = False
        self.check_button.setEnabled(True)
        self._image = image
        data = image.tobytes("raw", "RGBA")
        from PySide6.QtGui import QImage
        qimage = QImage(data, image.width, image.height,
                        image.width * 4, QImage.Format.Format_RGBA8888)
        self._pixmap = QPixmap.fromImage(qimage.copy())
        self.image_label.setPixmap(self._pixmap)
        self.image_label.resize(self._pixmap.size())
        self.save_button.setEnabled(True)
        self.status_label.setText(
            "Готово: DataMatrix 25×25 мм в полном размере. "
            "Наведите камеру телефона.")
        log_event("Быстрый DataMatrix: код проверен и построен", "ok")

    def _on_error(self, message: str) -> None:
        self._busy = False
        self.check_button.setEnabled(True)
        self.status_label.setText("Ошибка: " + message)
        log_event(f"Быстрый DataMatrix: ошибка {message}", "error")

    def _clear(self) -> None:
        self.code_edit.clear()
        self._pixmap = None
        self._image = None
        self.image_label.clear()
        self.image_label.setText("DataMatrix появится здесь")
        self.save_button.setEnabled(False)
        self.status_label.setText(
            "Вставьте код маркировки и нажмите «Проверить»")

    def _save_png(self) -> None:
        if self._image is None:
            return
        path, _ = QFileDialog.getSaveFileName(
            self, "Сохранить PNG", str(Path.home() / "datamatrix.png"),
            "PNG (*.png)")
        if not path:
            return
        try:
            self._image.save(path)
        except OSError as exc:
            QMessageBox.warning(self, "PNG", f"Не удалось сохранить: {exc}")
            return
        self.status_label.setText(f"Сохранено: {path}")
        log_event(f"DataMatrix сохранён: {path}", "ok")

    def set_code(self, code: str) -> None:
        self.code_edit.setPlainText(code)
