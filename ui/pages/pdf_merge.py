"""Qt-страница «Объединение PDF»: склеивает несколько PDF в один файл.

Каждый файл может содержать любое число страниц (по одной этикетке с
DataMatrix на странице). Порядок списка = порядок страниц в результате.
"""
from __future__ import annotations

import threading
from pathlib import Path

from PySide6.QtCore import Qt
from PySide6.QtGui import QDragEnterEvent, QDropEvent
from PySide6.QtWidgets import (
    QFileDialog,
    QGroupBox,
    QHBoxLayout,
    QLabel,
    QLineEdit,
    QListWidget,
    QListWidgetItem,
    QMessageBox,
    QProgressDialog,
    QPushButton,
    QVBoxLayout,
    QWidget,
)

from converter import merge_pdfs
from ui.icons import attach
from ui.logbus import log_event
from ui.settings import Settings
from ui.tasks import FnThread


class PdfMergePage(QWidget):
    """Объединение PDF: список файлов, порядок, папка и кнопка «Объединить»."""

    def __init__(self, settings: Settings, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self.settings = settings
        self._files: list[Path] = []
        self._pages: dict[Path, int] = {}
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
        layout.setSpacing(12)

        files_box = QGroupBox("PDF-файлы (порядок в списке = порядок страниц)")
        files_layout = QVBoxLayout(files_box)
        files_layout.setSpacing(8)

        self.list_widget = QListWidget()
        self.list_widget.setMinimumHeight(220)
        self.list_widget.setSelectionMode(
            QListWidget.SelectionMode.ExtendedSelection)
        self.list_widget.itemDoubleClicked.connect(lambda _i: self._open_file())
        files_layout.addWidget(self.list_widget, 1)

        self.info_label = QLabel("Файлов нет — добавьте PDF или перетащите их сюда.")
        self.info_label.setObjectName("Muted")
        files_layout.addWidget(self.info_label)

        buttons = QHBoxLayout()
        buttons.setSpacing(8)
        for text, icon_name, slot in (
            ("Добавить файлы…", "plus", self._pick_files),
            ("Добавить папку…", "folder", self._pick_folder),
            ("Убрать", "trash", self._remove_selected),
            ("Очистить", "erase", self._clear),
        ):
            button = QPushButton(text)
            attach(button, icon_name)
            button.clicked.connect(slot)
            buttons.addWidget(button)
        buttons.addSpacing(12)
        for text, icon_name, slot in (
            ("Вверх", "upload", lambda: self._move(-1)),
            ("Вниз", "download", lambda: self._move(1)),
            ("По алфавиту", "list", self._sort_by_name),
        ):
            button = QPushButton(text)
            attach(button, icon_name)
            button.clicked.connect(slot)
            buttons.addWidget(button)
        buttons.addStretch(1)
        files_layout.addLayout(buttons)
        layout.addWidget(files_box, 1)

        out_box = QGroupBox("Результат")
        out_layout = QVBoxLayout(out_box)
        row = QHBoxLayout()
        row.setSpacing(8)
        row.addWidget(QLabel("Сохранить как:"))
        self.output_edit = QLineEdit()
        self.output_edit.setPlaceholderText("путь подставится автоматически")
        row.addWidget(self.output_edit, 1)
        btn_dir = QPushButton("Папка…")
        attach(btn_dir, "folder")
        btn_dir.clicked.connect(self._pick_output_folder)
        row.addWidget(btn_dir)
        out_layout.addLayout(row)

        actions = QHBoxLayout()
        actions.setSpacing(8)
        self.btn_merge = QPushButton("Объединить")
        self.btn_merge.setObjectName("Primary")
        attach(self.btn_merge, "merge")
        self.btn_merge.clicked.connect(self._merge)
        actions.addWidget(self.btn_merge)
        self.btn_open = QPushButton("Открыть папку")
        attach(self.btn_open, "folder-open")
        self.btn_open.clicked.connect(self._open_folder)
        actions.addWidget(self.btn_open)
        actions.addStretch(1)
        out_layout.addLayout(actions)
        layout.addWidget(out_box)

    # --------------------------------------------------------------- files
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

    def _add_files(self, paths: list[Path]) -> None:
        added = 0
        for path in paths:
            try:
                path = Path(path)
            except TypeError:
                continue
            if not path.is_file() or path.suffix.lower() != ".pdf":
                continue
            if path in self._files:
                continue
            self._files.append(path)
            self._pages[path] = self._count_pages(path)
            added += 1
        if added:
            self._rebuild_list()
            self.settings.remember_dir(str(self._files[0].parent))
            log_event(f"Объединение PDF: добавлено файлов — {added}")
        self._refresh_output(self._default_output())

    @staticmethod
    def _count_pages(path: Path) -> int:
        try:
            import pymupdf

            with pymupdf.open(str(path)) as doc:
                return doc.page_count
        except Exception:
            return 0

    def _rebuild_list(self) -> None:
        selected = self._selected_paths()
        self.list_widget.clear()
        total_pages = 0
        for path in self._files:
            pages = self._pages.get(path, 0)
            total_pages += pages
            item = QListWidgetItem(f"{path.name}   ·   {pages} стр.")
            item.setToolTip(str(path))
            item.setData(Qt.ItemDataRole.UserRole, str(path))
            self.list_widget.addItem(item)
            if path in selected:
                item.setSelected(True)
        if not self._files:
            self.info_label.setText(
                "Файлов нет — добавьте PDF или перетащите их сюда.")
        else:
            self.info_label.setText(
                f"Файлов: {len(self._files)}   ·   страниц всего: {total_pages}")

    def _selected_paths(self) -> list[Path]:
        result = []
        for item in self.list_widget.selectedItems():
            path = item.data(Qt.ItemDataRole.UserRole)
            if path:
                result.append(Path(str(path)))
        return result

    def _remove_selected(self) -> None:
        for path in self._selected_paths():
            if path in self._files:
                self._files.remove(path)
                self._pages.pop(path, None)
        self._rebuild_list()
        self._refresh_output(self._default_output())

    def _clear(self) -> None:
        self._files.clear()
        self._pages.clear()
        self._rebuild_list()
        self._refresh_output(self._default_output())

    def _move(self, delta: int) -> None:
        selection = self._selected_paths()
        if not selection:
            return
        indices = [self._files.index(p) for p in selection if p in self._files]
        if not indices:
            return
        if delta < 0 and min(indices) == 0:
            return
        if delta > 0 and max(indices) == len(self._files) - 1:
            return
        order = range(len(indices)) if delta < 0 else range(len(indices) - 1, -1, -1)
        for i in order:
            index = indices[i]
            self._files[index], self._files[index + delta] = (
                self._files[index + delta], self._files[index])
        self._rebuild_list()

    def _sort_by_name(self) -> None:
        self._files.sort(key=lambda p: p.name.lower())
        self._rebuild_list()

    def _open_file(self) -> None:
        selection = self._selected_paths()
        if not selection:
            return
        try:
            import os

            os.startfile(str(selection[0]))
        except Exception as exc:
            QMessageBox.warning(self, "Открыть PDF", str(exc))

    # ---------------------------------------------------------------- drop
    def dragEnterEvent(self, event: QDragEnterEvent) -> None:
        if event.mimeData().hasUrls():
            event.acceptProposedAction()

    def dropEvent(self, event: QDropEvent) -> None:
        files: list[Path] = []
        for url in event.mimeData().urls():
            path = Path(url.toLocalFile())
            if path.is_dir():
                files.extend(sorted(path.glob("*.pdf")))
            elif path.suffix.lower() == ".pdf":
                files.append(path)
        if files:
            self._add_files(files)
            event.acceptProposedAction()

    # -------------------------------------------------------------- output
    def _initial_dir(self) -> Path:
        last = self.settings.get("last_dir") or self.settings.get("last_output_dir")
        if isinstance(last, str) and Path(last).is_dir():
            return Path(last)
        return self._default_folder()

    def _default_folder(self) -> Path:
        saved = self.settings.get("output_dir")
        if isinstance(saved, str) and saved.strip() and Path(saved).is_dir():
            return Path(saved)
        downloads = Path.home() / "Downloads"
        if downloads.is_dir():
            return downloads
        docs = Path.home() / "Documents"
        return docs if docs.is_dir() else Path.home()

    def _default_output(self) -> Path:
        return self._default_folder() / "объединённый.pdf"

    def _refresh_output(self, path: Path) -> None:
        text = self.output_edit.text().strip()
        if not text:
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
        self.settings.store({"output_dir": folder})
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

    # --------------------------------------------------------------- merge
    def _merge(self) -> None:
        if self._busy:
            QMessageBox.information(
                self, "Объединение PDF", "Дождитесь завершения операции.")
            return
        if not self._files:
            QMessageBox.warning(
                self, "Объединение PDF", "Добавьте хотя бы один PDF-файл.")
            return
        target = Path(self.output_edit.text().strip() or self._default_output())
        if target.suffix.lower() != ".pdf":
            target = target.with_suffix(".pdf")
        self.output_edit.setText(str(target))

        self._cancel_event = threading.Event()
        self._open_progress(len(self._files))
        self._set_busy(True)

        def work(thread: FnThread):
            return merge_pdfs(
                list(self._files), target,
                progress_cb=lambda done, total: thread.report(done, total),
                cancel_event=self._cancel_event,
            )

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
            dialog.setLabelText(f"Объединено файлов: {done} из {total}")

    def _on_done(self, result: object) -> None:
        self._close_progress()
        self._set_busy(False)
        pages, problems, saved = result  # type: ignore[misc]
        if not saved:
            message = problems or "не удалось объединить PDF"
            log_event(f"Объединение PDF: ошибка — {message}")
            QMessageBox.critical(self, "Ошибка объединения", str(message))
            return
        log_event(f"Объединение PDF: готово, страниц — {pages}, файл — {saved}")
        text = f"PDF объединён.\nСтраниц: {pages}\n\nФайл:\n{saved}"
        if problems:
            text += f"\n\nПропущены проблемные файлы:\n{problems}"
            QMessageBox.warning(self, "Объединение завершено", text)
        else:
            QMessageBox.information(self, "Готово", text)

    def _on_failed(self, message: str) -> None:
        self._close_progress()
        self._set_busy(False)
        log_event(f"Объединение PDF: ошибка — {message}")
        QMessageBox.critical(self, "Ошибка объединения", message)

    # ------------------------------------------------------------ progress
    def _open_progress(self, total: int) -> None:
        self._close_progress()
        dialog = QProgressDialog(
            "Объединение PDF…", "Отмена", 0, max(1, total), self)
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

    # ------------------------------------------------------------ settings
    def _restore_settings(self) -> None:
        saved = self.settings.get("merge_output")
        if isinstance(saved, str) and saved.strip():
            self.output_edit.setText(saved)

    def save_settings(self) -> None:
        self.settings.store({"merge_output": self.output_edit.text().strip()})
