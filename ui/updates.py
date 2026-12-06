"""Проверка и установка обновлений для Qt-версии."""
from __future__ import annotations

import os
import tempfile
from pathlib import Path

from PySide6.QtCore import QObject, QUrl
from PySide6.QtGui import QDesktopServices
from PySide6.QtWidgets import QApplication, QMessageBox, QProgressDialog

from ui.logbus import log_event
from ui.tasks import FnThread
from updater import RELEASE_PAGE_URL, check_for_update, download_file, run_self_update
from version import APP_VERSION


class UpdateManager(QObject):
    def __init__(self, window, parent=None) -> None:
        super().__init__(parent)
        self._window = window
        self._threads: list[FnThread] = []
        self._busy = False

    def check(self, manual: bool = False) -> None:
        if self._busy or os.environ.get("DCTOOLS_TEST"):
            return
        self._busy = True
        if manual:
            log_event("Обновление: проверка версии…")

        thread = FnThread(lambda _t: check_for_update(), self)
        thread.done.connect(lambda result: self._on_checked(result, manual))
        thread.failed.connect(lambda message: self._on_failed(message, manual))
        self._threads = [t for t in self._threads if t.isRunning()]
        self._threads.append(thread)
        thread.start()

    def _on_checked(self, result: dict, manual: bool) -> None:
        self._busy = False
        if result.get("status") != "ok":
            if manual:
                QMessageBox.information(
                    self._window, "Обновление",
                    "Не удалось проверить обновления. Проверьте подключение "
                    "к интернету и попробуйте ещё раз.")
            return
        update = result.get("update")
        if not update:
            if manual:
                QMessageBox.information(
                    self._window, "Обновление",
                    f"Установлена последняя версия v{APP_VERSION}.")
            return
        version = str(update.get("version") or "")
        notes = (update.get("notes") or "").strip()
        message = (f"Доступна новая версия v{version}.\n"
                   f"Текущая версия: v{APP_VERSION}.\n\n"
                   "Скачать и установить её сейчас?")
        if notes:
            message += f"\n\nЧто нового:\n{notes}"
        answer = QMessageBox.question(
            self._window, "Обновление DC Tools", message,
            QMessageBox.StandardButton.Yes | QMessageBox.StandardButton.No,
            QMessageBox.StandardButton.Yes,
        )
        if answer != QMessageBox.StandardButton.Yes:
            return
        self._download(update)

    def _download(self, update: dict) -> None:
        version = str(update.get("version") or "")
        url = str(update.get("url") or "")
        if not url:
            QMessageBox.warning(self._window, "Обновление",
                                "В описании обновления нет ссылки на файл.")
            return
        dest = Path(tempfile.gettempdir()) / f"DCTools_update_{version}.exe"
        dialog = QProgressDialog(
            f"Скачивание обновления v{version}…", "Отмена", 0, 100,
            self._window)
        dialog.setWindowTitle("Обновление")
        dialog.setWindowModality(
            __import__("PySide6.QtCore", fromlist=["Qt"]).Qt.WindowModality
            .WindowModal)
        dialog.setMinimumDuration(0)
        dialog.setValue(0)

        def work(thread: FnThread):
            ok = download_file(url, dest, progress=thread.report)
            if not ok:
                raise RuntimeError("не удалось скачать файл обновления")
            return str(dest)

        thread = FnThread(work, self)
        thread.progress.connect(
            lambda done, total: dialog.setValue(
                int(done * 100 / total) if total else 0))
        thread.done.connect(lambda path: self._apply(path, dialog))
        thread.failed.connect(lambda message: self._download_failed(message, dialog))
        dialog.canceled.connect(thread.requestInterruption)
        self._threads = [t for t in self._threads if t.isRunning()]
        self._threads.append(thread)
        thread.start()

    def _download_failed(self, message: str, dialog: QProgressDialog) -> None:
        dialog.close()
        log_event(f"Обновление: ошибка загрузки — {message}", "error")
        self._offer_manual(message)

    def _apply(self, path: str, dialog: QProgressDialog) -> None:
        dialog.close()
        error = run_self_update(path)
        if error:
            log_event(f"Обновление не запущено: {error}", "error")
            self._offer_manual(error)
            return
        log_event("Обновление: установщик запущен, программа перезапустится", "ok")
        QMessageBox.information(
            self._window, "Обновление",
            "Обновление скачано. Программа закроется и перезапустится "
            "в новой версии.")
        QApplication.quit()

    def _offer_manual(self, error: str) -> None:
        answer = QMessageBox.question(
            self._window, "Обновление",
            f"Автоматическое обновление не удалось:\n{error}\n\n"
            "Открыть страницу загрузки, чтобы скачать вручную?",
            QMessageBox.StandardButton.Yes | QMessageBox.StandardButton.No,
            QMessageBox.StandardButton.Yes,
        )
        if answer == QMessageBox.StandardButton.Yes:
            open_release_page()


def open_release_page() -> None:
    QDesktopServices.openUrl(QUrl(RELEASE_PAGE_URL))
