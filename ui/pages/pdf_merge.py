"""Qt-страница «Объединение PDF»: превью страниц и сборка одного файла.

Каждый добавленный PDF раскладывается на страницы-превью. У страницы есть
кнопки: повернуть влево/вправо, поднять/опустить в порядке, увеличить и
удалить. Итоговый PDF собирается из выбранных страниц в текущем порядке,
с закладками по именам файлов; при желании проверяется читаемость DataMatrix.
"""
from __future__ import annotations

import threading
from dataclasses import dataclass
from pathlib import Path

from PySide6.QtCore import QSize, Qt
from PySide6.QtGui import QDragEnterEvent, QDropEvent, QPixmap, QTransform
from PySide6.QtWidgets import (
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
    QProgressDialog,
    QPushButton,
    QScrollArea,
    QToolButton,
    QVBoxLayout,
    QWidget,
)

from converter import decode_pdf_codes, merge_pdf_pages
from ui import paths
from ui.icons import attach
from ui.logbus import log_event
from ui.settings import Settings
from ui.tasks import FnThread

THUMB_WIDTH = 150
COLUMNS = 5


@dataclass
class PageRef:
    """Одна страница исходного PDF с добавочным поворотом."""

    path: Path
    index: int
    rotation: int = 0


class PdfMergePage(QWidget):
    """Сборка PDF из страниц: превью, правка, объединение."""

    def __init__(self, settings: Settings, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self.settings = settings
        self._items: list[PageRef] = []
        self._thumbs: dict[tuple[str, int, int], QPixmap] = {}
        self._busy = False
        self._progress_dialog: QProgressDialog | None = None
        self._cancel_event = threading.Event()
        self._threads: list[FnThread] = []
        self.setAcceptDrops(True)
        self._build_ui()
        self._refresh_output(self._default_output())

    # ------------------------------------------------------------------ UI
    def _build_ui(self) -> None:
        layout = QVBoxLayout(self)
        layout.setContentsMargins(0, 0, 0, 0)
        layout.setSpacing(10)

        toolbar = QHBoxLayout()
        toolbar.setSpacing(8)
        for text, icon_name, slot in (
            ("Добавить файлы…", "plus", self._pick_files),
            ("Добавить папку…", "folder", self._pick_folder),
            ("Очистить", "erase", self._clear),
        ):
            button = QPushButton(text)
            attach(button, icon_name)
            button.clicked.connect(slot)
            toolbar.addWidget(button)
        self.check_codes = QCheckBox("Проверить DataMatrix после сборки")
        self.check_codes.setToolTip(
            "После объединения программа перечитает коды DataMatrix "
            "и покажет, сколько их найдено (может занять время).")
        toolbar.addWidget(self.check_codes)
        toolbar.addStretch(1)
        self.info_label = QLabel("Страниц нет — добавьте PDF или перетащите сюда.")
        self.info_label.setObjectName("Muted")
        toolbar.addWidget(self.info_label)
        layout.addLayout(toolbar)

        self.scroll = QScrollArea()
        self.scroll.setWidgetResizable(True)
        self.scroll.setFrameShape(QFrame.Shape.NoFrame)
        self.grid_holder = QWidget()
        self.grid = QGridLayout(self.grid_holder)
        self.grid.setContentsMargins(0, 0, 6, 0)
        self.grid.setSpacing(10)
        self.scroll.setWidget(self.grid_holder)
        layout.addWidget(self.scroll, 1)

        out_box = QGroupBox("Результат")
        out_layout = QHBoxLayout(out_box)
        out_layout.setSpacing(8)
        out_layout.addWidget(QLabel("Сохранить как:"))
        self.output_edit = QLineEdit()
        self.output_edit.setPlaceholderText("путь подставится автоматически")
        out_layout.addWidget(self.output_edit, 1)
        btn_dir = QPushButton("Папка…")
        attach(btn_dir, "folder")
        btn_dir.clicked.connect(self._pick_output_folder)
        out_layout.addWidget(btn_dir)
        self.btn_merge = QPushButton("Объединить")
        self.btn_merge.setObjectName("Primary")
        attach(self.btn_merge, "merge")
        self.btn_merge.clicked.connect(self._merge)
        out_layout.addWidget(self.btn_merge)
        self.btn_open = QPushButton("Открыть папку")
        attach(self.btn_open, "folder-open")
        self.btn_open.clicked.connect(self._open_folder)
        out_layout.addWidget(self.btn_open)
        layout.addWidget(out_box)

    # -------------------------------------------------------------- добавление
    def _pick_files(self) -> None:
        files, _ = QFileDialog.getOpenFileNames(
            self, "Выберите PDF-файлы", str(self._initial_dir()),
            "PDF (*.pdf);;Все файлы (*.*)")
        if files:
            self._add_files([Path(f) for f in files])

    def _pick_folder(self) -> None:
        folder = QFileDialog.getExistingDirectory(
            self, "Папка с PDF-файлами", str(self._initial_dir()))
        if not folder:
            return
        found = sorted(Path(folder).glob("*.pdf"))
        if not found:
            QMessageBox.information(
                self, "Папка", "В выбранной папке нет PDF-файлов.")
            return
        self._add_files(found)

    def _add_files(self, file_paths: list[Path]) -> None:
        import pymupdf

        added_pages = 0
        for path in file_paths:
            path = Path(path)
            if not path.is_file() or path.suffix.lower() != ".pdf":
                continue
            if any(item.path == path for item in self._items):
                continue
            try:
                with pymupdf.open(str(path)) as doc:
                    count = doc.page_count
            except Exception as exc:
                log_event(f"Объединение PDF: не удалось открыть {path.name}: {exc}",
                          "error")
                continue
            for index in range(count):
                self._items.append(PageRef(path, index))
            added_pages += count
        if added_pages:
            self.settings.remember_dir(str(self._items[0].path.parent))
            log_event(f"Объединение PDF: добавлено страниц — {added_pages}")
        self._rebuild()

    def _clear(self) -> None:
        self._items.clear()
        self._thumbs.clear()
        self._rebuild()

    # ---------------------------------------------------------------- превью
    def _thumb(self, item: PageRef) -> QPixmap:
        key = (str(item.path), item.index, item.rotation % 360)
        cached = self._thumbs.get(key)
        if cached is not None:
            return cached
        pixmap = QPixmap()
        try:
            import pymupdf

            with pymupdf.open(str(item.path)) as doc:
                page = doc[item.index]
                zoom = THUMB_WIDTH / max(page.rect.width, 1)
                pix = page.get_pixmap(
                    matrix=pymupdf.Matrix(zoom, zoom), alpha=False)
                image = QImageFromBytes(pix.samples, pix.width, pix.height)
                pixmap = QPixmap.fromImage(image)
        except Exception:
            pixmap = QPixmap(THUMB_WIDTH, THUMB_WIDTH // 2)
            pixmap.fill(Qt.GlobalColor.lightGray)
        rotation = item.rotation % 360
        if rotation:
            pixmap = pixmap.transformed(QTransform().rotate(rotation))
        self._thumbs[key] = pixmap
        return pixmap

    def _rebuild(self) -> None:
        while self.grid.count():
            entry = self.grid.takeAt(0)
            widget = entry.widget()
            if widget is not None:
                widget.deleteLater()
        for position, item in enumerate(self._items):
            row, column = divmod(position, COLUMNS)
            self.grid.addWidget(self._card(item, position), row, column)
        total = len(self._items)
        if total:
            self.info_label.setText(f"Страниц: {total}")
        else:
            self.info_label.setText(
                "Страниц нет — добавьте PDF или перетащите сюда.")
        self._refresh_output(self._default_output())

    def _card(self, item: PageRef, position: int) -> QWidget:
        card = QFrame()
        card.setObjectName("Card")
        layout = QVBoxLayout(card)
        layout.setContentsMargins(6, 6, 6, 6)
        layout.setSpacing(4)

        preview = QLabel()
        preview.setPixmap(self._thumb(item))
        preview.setAlignment(Qt.AlignmentFlag.AlignCenter)
        preview.setCursor(Qt.CursorShape.PointingHandCursor)
        preview.setToolTip("Нажмите, чтобы увеличить")
        preview.mousePressEvent = lambda _e, p=position: self._enlarge(p)  # noqa: ARG005
        layout.addWidget(preview)

        caption = QLabel(f"{item.path.name} · стр. {item.index + 1}")
        caption.setObjectName("Muted")
        caption.setAlignment(Qt.AlignmentFlag.AlignCenter)
        layout.addWidget(caption)

        buttons = QHBoxLayout()
        buttons.setSpacing(2)
        for text, tooltip, slot in (
            ("↺", "Повернуть влево", lambda p=position: self._rotate(p, -90)),
            ("↻", "Повернуть вправо", lambda p=position: self._rotate(p, 90)),
            ("↑", "Выше в порядке", lambda p=position: self._shift(p, -1)),
            ("↓", "Ниже в порядке", lambda p=position: self._shift(p, 1)),
            ("⤢", "Увеличить", lambda p=position: self._enlarge(p)),
            ("✕", "Удалить страницу", lambda p=position: self._remove(p)),
        ):
            button = QToolButton()
            button.setText(text)
            button.setToolTip(tooltip)
            button.setFixedSize(QSize(24, 24))
            button.clicked.connect(slot)
            buttons.addWidget(button)
        buttons.addStretch(1)
        layout.addLayout(buttons)
        return card

    def _rotate(self, position: int, delta: int) -> None:
        if 0 <= position < len(self._items):
            item = self._items[position]
            item.rotation = (item.rotation + delta) % 360
            self._rebuild()

    def _shift(self, position: int, delta: int) -> None:
        target = position + delta
        if 0 <= position < len(self._items) and 0 <= target < len(self._items):
            self._items[position], self._items[target] = (
                self._items[target], self._items[position])
            self._rebuild()

    def _remove(self, position: int) -> None:
        if 0 <= position < len(self._items):
            self._items.pop(position)
            self._rebuild()

    def _enlarge(self, position: int) -> None:
        if not (0 <= position < len(self._items)):
            return
        item = self._items[position]
        dialog = QDialog(self)
        dialog.setWindowTitle(f"{item.path.name} — стр. {item.index + 1}")
        dialog.resize(760, 860)
        layout = QVBoxLayout(dialog)
        scroll = QScrollArea(dialog)
        scroll.setWidgetResizable(True)
        label = QLabel()
        label.setAlignment(Qt.AlignmentFlag.AlignCenter)
        label.setPixmap(self._large_thumb(item))
        scroll.setWidget(label)
        layout.addWidget(scroll, 1)
        buttons = QHBoxLayout()
        buttons.addStretch(1)
        rotate = QPushButton("Повернуть")
        attach(rotate, "refresh")
        rotate.clicked.connect(lambda: self._rotate(position, 90))
        buttons.addWidget(rotate)
        close = QPushButton("Закрыть")
        attach(close, "cross")
        close.clicked.connect(dialog.accept)
        buttons.addWidget(close)
        layout.addLayout(buttons)
        dialog.exec()

    def _large_thumb(self, item: PageRef) -> QPixmap:
        try:
            import pymupdf

            with pymupdf.open(str(item.path)) as doc:
                page = doc[item.index]
                zoom = 720 / max(page.rect.width, 1)
                pix = page.get_pixmap(
                    matrix=pymupdf.Matrix(zoom, zoom), alpha=False)
                pixmap = QPixmap.fromImage(
                    QImageFromBytes(pix.samples, pix.width, pix.height))
                rotation = item.rotation % 360
                if rotation:
                    pixmap = pixmap.transformed(QTransform().rotate(rotation))
                return pixmap
        except Exception:
            return QPixmap(400, 300)

    # ---------------------------------------------------------------- drag&drop
    def dragEnterEvent(self, event: QDragEnterEvent) -> None:
        if event.mimeData().hasUrls():
            event.acceptProposedAction()

    def dropEvent(self, event: QDropEvent) -> None:
        file_paths: list[Path] = []
        for url in event.mimeData().urls():
            path = Path(url.toLocalFile())
            if path.is_dir():
                file_paths.extend(sorted(path.glob("*.pdf")))
            elif path.suffix.lower() == ".pdf":
                file_paths.append(path)
        if file_paths:
            self._add_files(file_paths)
            event.acceptProposedAction()

    # ---------------------------------------------------------------- вывод
    def _initial_dir(self) -> Path:
        last = self.settings.get("last_dir") or self.settings.get("last_output_dir")
        if isinstance(last, str) and Path(last).is_dir():
            return Path(last)
        return self._default_folder()

    def _default_folder(self) -> Path:
        return paths.output_dir(self.settings)

    def _default_output(self) -> Path:
        return self._default_folder() / "объединённый.pdf"

    def _refresh_output(self, path: Path) -> None:
        if not self.output_edit.text().strip():
            self.output_edit.setText(str(path))
        self.output_edit.setCursorPosition(0)

    def _pick_output_folder(self) -> None:
        current = Path(self.output_edit.text().strip() or self._default_output())
        start = current.parent if current.parent.is_dir() else self._default_folder()
        folder = QFileDialog.getExistingDirectory(
            self, "Папка для объединённого PDF", str(start))
        if not folder:
            return
        target = Path(folder) / (current.name or "объединённый.pdf")
        self.output_edit.setText(str(target))
        self.output_edit.setCursorPosition(0)
        paths.set_output_dir(self.settings, folder)
        self.settings.remember_dir(folder)

    def _open_folder(self) -> None:
        target = Path(self.output_edit.text().strip() or self._default_output())
        folder = target.parent
        if not folder.is_dir():
            folder = self._default_folder()
        try:
            import os

            os.startfile(str(folder))
        except Exception as exc:
            QMessageBox.warning(self, "Открыть папку", str(exc))

    # --------------------------------------------------------------- сборка
    def _merge(self) -> None:
        if self._busy:
            QMessageBox.information(
                self, "Объединение PDF", "Дождитесь завершения операции.")
            return
        if not self._items:
            QMessageBox.warning(
                self, "Объединение PDF", "Добавьте хотя бы один PDF-файл.")
            return
        target = Path(self.output_edit.text().strip() or self._default_output())
        if target.suffix.lower() != ".pdf":
            target = target.with_suffix(".pdf")
        self.output_edit.setText(str(target))

        items = [(item.path, item.index, item.rotation)
                 for item in self._items]
        check_codes = self.check_codes.isChecked()
        self._cancel_event = threading.Event()
        self._open_progress(len(items))
        self._set_busy(True)

        def work(thread: FnThread):
            pages, problems, saved = merge_pdf_pages(
                items, target,
                progress_cb=lambda done, total: thread.report(done, total),
                cancel_event=self._cancel_event,
            )
            codes = None
            if saved is not None and check_codes and not self._cancel_event.is_set():
                try:
                    codes = len(decode_pdf_codes(saved))
                except Exception as exc:
                    problems = (problems + "; " if problems else "") + (
                        f"проверка кодов: {exc}")
            return {"pages": pages, "problems": problems,
                    "saved": saved, "codes": codes}

        thread = FnThread(work, self)
        thread.done.connect(self._on_done)
        thread.failed.connect(self._on_failed)
        thread.progress.connect(self._on_progress)
        self._threads = [t for t in self._threads if t.isRunning()]
        self._threads.append(thread)
        thread.start()

    def _on_progress(self, done: int, total: int) -> None:
        dialog = self._progress_dialog
        if dialog is not None:
            dialog.setMaximum(max(1, total))
            dialog.setValue(min(done, total))
            dialog.setLabelText(f"Собрано страниц: {done} из {total}")

    def _on_done(self, result: object) -> None:
        self._close_progress()
        self._set_busy(False)
        data = result  # type: ignore[assignment]
        saved = data.get("saved")
        if not saved:
            message = data.get("problems") or "не удалось собрать PDF"
            log_event(f"Объединение PDF: ошибка — {message}", "error")
            QMessageBox.critical(self, "Ошибка объединения", str(message))
            return
        text = f"PDF собран.\nСтраниц: {data['pages']}\n\nФайл:\n{saved}"
        if data.get("codes") is not None:
            text += f"\n\nНайдено кодов DataMatrix: {data['codes']}"
            if data["codes"] < data["pages"]:
                text += (f"\nВнимание: кодов меньше, чем страниц "
                         f"({data['codes']} из {data['pages']}).")
        problems = data.get("problems")
        if problems:
            text += f"\n\nЗамечания:\n{problems}"
            QMessageBox.warning(self, "Сборка завершена", text)
        else:
            QMessageBox.information(self, "Готово", text)
        log_event(f"Объединение PDF: готово, страниц — {data['pages']}, "
                  f"файл — {saved}")

    def _on_failed(self, message: str) -> None:
        self._close_progress()
        self._set_busy(False)
        log_event(f"Объединение PDF: ошибка — {message}", "error")
        QMessageBox.critical(self, "Ошибка объединения", message)

    # ------------------------------------------------------------- прогресс
    def _open_progress(self, total: int) -> None:
        self._close_progress()
        dialog = QProgressDialog(
            "Сборка PDF…", "Отмена", 0, max(1, total), self)
        dialog.setWindowTitle("Объединение PDF")
        dialog.setWindowModality(Qt.WindowModality.WindowModal)
        dialog.setMinimumDuration(0)
        dialog.setAutoClose(False)
        dialog.setAutoReset(False)
        dialog.canceled.connect(self._cancel_event.set)
        dialog.show()
        self._progress_dialog = dialog

    def _close_progress(self) -> None:
        dialog = self._progress_dialog
        if dialog is not None:
            try:
                dialog.close()
                dialog.deleteLater()
            except Exception:
                pass
            self._progress_dialog = None

    def _set_busy(self, busy: bool) -> None:
        self._busy = busy
        self.btn_merge.setEnabled(not busy)


def QImageFromBytes(samples: bytes, width: int, height: int):
    """Собирает QImage из сырых RGB-байтов pymupdf."""
    from PySide6.QtGui import QImage

    return QImage(samples, width, height, width * 3,
                  QImage.Format.Format_RGB888).copy()
