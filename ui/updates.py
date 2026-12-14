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
        # Никаких модальных окон: helper ждёт завершения процесса ограниченное
        # время. Раньше QMessageBox.information висел до нажатия «OK», helper
        # не дожидался и отменял обновление, а программа оставалась старой.
        self._window.close()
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


def show_update_result(window) -> None:
    """Показывает причину неудавшегося обновления, оставленную helper-ом.

    Файл результата пишется в %TEMP%\\dctools_update_result.txt; успешное
    обновление («ok») не показываем, а ошибку — один раз, затем удаляем."""
    path = Path(tempfile.gettempdir()) / "dctools_update_result.txt"
    try:
        text = path.read_text(encoding="utf-8").strip()
        path.unlink(missing_ok=True)
    except Exception:
        return
    if not text or text == "ok":
        return
    QMessageBox.warning(
        window, "Обновление",
        f"Обновление не установлено: {text}")


def _unique_download(path: Path) -> Path:
    """Не перезаписывает уже скачанный установщик: « (2)», « (3)»…"""
    if not path.exists():
        return path
    stem, suffix = path.stem, path.suffix
    n = 2
    while True:
        candidate = path.with_name(f"{stem} ({n}){suffix}")
        if not candidate.exists():
            return candidate
        n += 1


class RustInstaller(QObject):
    """Справка → «Скачать DCTools Rust…»: установщик Rust-версии.

    Читает update-rust.json в фоне, показывает версию и примечания,
    скачивает установщик в «Загрузки» и предлагает запустить.
    Python-версия при этом остаётся установленной."""

    def __init__(self, window, parent=None) -> None:
        super().__init__(parent)
        self._window = window
        self._threads: list[FnThread] = []
        self._busy = False

    def start(self) -> None:
        if self._busy or os.environ.get("DCTOOLS_TEST"):
            return
        from rust_release import fetch_rust_release

        self._busy = True
        log_event("Rust-версия: проверка манифеста…")
        thread = FnThread(lambda _t: fetch_rust_release(), self)
        thread.done.connect(self._on_manifest)
        thread.failed.connect(self._on_manifest_failed)
        self._threads = [t for t in self._threads if t.isRunning()]
        self._threads.append(thread)
        thread.start()

    def _on_manifest_failed(self, message: str) -> None:
        self._busy = False
        QMessageBox.warning(
            self._window, "DCTools Rust",
            f"Не удалось проверить Rust-версию:\n{message}")

    def _on_manifest(self, info: dict) -> None:
        version = str(info.get("version") or "").strip()
        notes = str(info.get("notes") or "").strip()
        message = (
            f"Доступна Rust-версия DCTools {version}."
            if version
            else "Доступна Rust-версия DCTools."
        )
        if notes:
            message += f"\n\nЧто нового:\n{notes}"
        message += ("\n\nСкачать установщик в папку «Загрузки»?\n"
                    "Python-версия останется установленной.")
        answer = QMessageBox.question(
            self._window, "Скачать DCTools Rust", message,
            QMessageBox.StandardButton.Yes | QMessageBox.StandardButton.No,
            QMessageBox.StandardButton.Yes,
        )
        if answer != QMessageBox.StandardButton.Yes:
            self._busy = False
            return
        self._download(info)

    def _download(self, info: dict) -> None:
        url = str(info.get("url") or "").strip()
        if not url:
            self._busy = False
            QMessageBox.warning(self._window, "DCTools Rust",
                                "В манифесте нет ссылки на установщик.")
            return
        downloads = Path.home() / "Downloads"
        if not downloads.is_dir():
            downloads = Path.home()
        dest = _unique_download(downloads / "dctools-rust_setup.exe")

        dialog = QProgressDialog(
            "Скачивание установщика DCTools Rust…", "Отмена", 0, 100,
            self._window)
        dialog.setWindowTitle("DCTools Rust")
        dialog.setWindowModality(
            __import__("PySide6.QtCore", fromlist=["Qt"]).Qt.WindowModality
            .WindowModal)
        dialog.setMinimumDuration(0)
        dialog.setValue(0)

        def work(thread: FnThread):
            ok = download_file(url, dest, progress=thread.report)
            if not ok:
                raise RuntimeError("не удалось скачать установщик")
            return str(dest)

        thread = FnThread(work, self)
        thread.progress.connect(
            lambda done, total: dialog.setValue(
                int(done * 100 / total) if total else 0))
        thread.done.connect(lambda path: self._finished(path, dialog))
        thread.failed.connect(lambda message: self._failed(message, dialog))
        dialog.canceled.connect(thread.requestInterruption)
        self._threads = [t for t in self._threads if t.isRunning()]
        self._threads.append(thread)
        thread.start()

    def _failed(self, message: str, dialog: QProgressDialog) -> None:
        self._busy = False
        dialog.close()
        log_event(f"Установщик Rust: ошибка загрузки — {message}", "error")
        QMessageBox.warning(
            self._window, "DCTools Rust",
            f"Не удалось скачать установщик:\n{message}")

    def _finished(self, path: str, dialog: QProgressDialog) -> None:
        self._busy = False
        dialog.close()
        log_event(f"Установщик Rust скачан: {path}", "ok")
        answer = QMessageBox.question(
            self._window, "DCTools Rust",
            f"Установщик сохранён:\n{path}\n\nЗапустить установку сейчас?",
            QMessageBox.StandardButton.Yes | QMessageBox.StandardButton.No,
            QMessageBox.StandardButton.Yes,
        )
        if answer == QMessageBox.StandardButton.Yes:
            QDesktopServices.openUrl(QUrl.fromLocalFile(path))
        else:
            QDesktopServices.openUrl(QUrl.fromLocalFile(str(Path(path).parent)))
