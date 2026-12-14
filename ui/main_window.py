"""Главное окно Qt-версии DC Tools."""
from __future__ import annotations

import json
import threading
from pathlib import Path

from PySide6.QtCore import QSize, Qt, QTimer, QUrl
from PySide6.QtGui import (QAction, QActionGroup, QDesktopServices,
                           QGuiApplication, QIcon, QPixmap)
from PySide6.QtWidgets import (
    QApplication,
    QButtonGroup,
    QCheckBox,
    QFileDialog,
    QFrame,
    QHBoxLayout,
    QLabel,
    QMainWindow,
    QMessageBox,
    QPushButton,
    QSizePolicy,
    QStackedWidget,
    QToolButton,
    QVBoxLayout,
    QWidget,
)

from app_paths import app_base_dir, config_path
from ui import paths
from ui.geometry import fit_on_screen
from ui.icons import icon, retint
from ui.logbus import log_event
from ui.pages.converter import ConverterPage
from ui.pages.pdf_merge import PdfMergePage
from ui.pages.dm_labels import DmLabelsPage
from ui.pages.ean_label import EanLabelPage
from ui.pages.journal import JournalPage
from ui.pages.pdf_csv import PdfCsvPage
from ui.pages.quick_dm import QuickDmPage
from ui.pages.scanner import ScannerPage
from ui.registry import refresh_uninstall_entry
from ui.settings import Settings
from ui.theme import (THEME_ALIASES, THEME_LABELS, THEME_ORDER,
                      palette, stylesheet)
from ui.updates import (RustInstaller, UpdateManager, open_release_page,
                        show_update_result)
from version import APP_VERSION

NAV_SHORT = {
    # сокращаем только очень длинные названия; «Объединение PDF» — полностью
    "Этикетки DataMatrix": "Этикетки ДМ",
    "Быстрый DataMatrix": "Быстрый ДМ",
}

THEME_ICONS = {"sapphire": "moon", "sapphire-light": "sun",
               "graphite": "contrast", "aurora": "sparkles"}


def _logo_path():
    base = app_base_dir()
    for candidate in (
        base / "icons" / "dc-tools-256.png",
        base / "logo.png",
        base / "centrdelfin.ico",
    ):
        if candidate.is_file():
            return candidate
    return None


NAV_ITEMS = [
    "Этикетки DataMatrix",
    "Быстрый DataMatrix",
    "Сканер",
    "PDF → CSV",
    "Конвертер",
    "Объединение PDF",
    "Этикетка",
    "Журнал",
]

NAV_ICONS = {
    "PDF → CSV": "doc",
    "Этикетки DataMatrix": "grid",
    "Быстрый DataMatrix": "zap",
    "Сканер": "scan",
    "Конвертер": "convert",
    "Объединение PDF": "merge",
    "Этикетка": "barcode",
    "Журнал": "journal",
}


class PlaceholderPage(QWidget):
    def __init__(self, title: str, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        layout = QVBoxLayout(self)
        layout.addStretch(1)
        heading = QLabel(title, self)
        heading.setStyleSheet("font-size: 18pt; font-weight: 600;")
        heading.setAlignment(Qt.AlignmentFlag.AlignCenter)
        layout.addWidget(heading)
        note = QLabel(
            "Этот раздел ещё переносится с Tkinter на Qt.\n"
            "Функциональность старой версии продолжает работать в DC Tools.",
            self,
        )
        note.setObjectName("Muted")
        note.setAlignment(Qt.AlignmentFlag.AlignCenter)
        layout.addWidget(note)
        layout.addStretch(1)


class MainWindow(QMainWindow):
    def __init__(self) -> None:
        super().__init__()
        self.settings = Settings()
        stored = self.settings.get("theme")
        if isinstance(stored, str) and stored in THEME_ALIASES:
            stored = THEME_ALIASES[stored]
        if not isinstance(stored, str) or stored not in THEME_ORDER:
            stored = "sapphire" if self.settings.get("dark_mode", False) else "sapphire-light"
        self.theme = stored
        self.dark = self.theme == "dark"

        self.setWindowTitle(f"DC Tools v{APP_VERSION}")
        self.resize(1440, 860)
        self.setMinimumSize(1080, 640)

        icon_path = _logo_path()
        if icon_path is not None:
            self.setWindowIcon(QIcon(str(icon_path)))

        central = QWidget(self)
        root = QVBoxLayout(central)
        root.setContentsMargins(10, 8, 10, 10)
        root.setSpacing(8)

        body = QHBoxLayout()
        body.setSpacing(10)
        self._left_col = QVBoxLayout()
        self._left_col.setSpacing(10)
        self._left_col.addWidget(self._build_sidebar(central), 0,
                                 Qt.AlignmentFlag.AlignTop)
        body.addLayout(self._left_col, 0)
        self.stack = QStackedWidget(central)
        body.addWidget(self.stack, 1)
        root.addLayout(body, 1)
        self.setCentralWidget(central)

        self.dm_page = DmLabelsPage(self.settings, self)
        self.journal_page = JournalPage(self)
        self.pdf_page = PdfCsvPage(self.settings, self)
        self.conv_page = ConverterPage(self.settings, self)
        self.merge_page = PdfMergePage(self.settings, self)
        self.quick_page = QuickDmPage(self)
        self.scanner_page = ScannerPage(self)
        self.ean_page = EanLabelPage(self.settings, self)
        self.pages: dict[str, QWidget] = {}
        for name in NAV_ITEMS:
            if name == "Этикетки DataMatrix":
                page: QWidget = self.dm_page
            elif name == "Журнал":
                page = self.journal_page
            elif name == "PDF → CSV":
                page = self.pdf_page
            elif name == "Конвертер":
                page = self.conv_page
            elif name == "Объединение PDF":
                page = self.merge_page
            elif name == "Быстрый DataMatrix":
                page = self.quick_page
            elif name == "Сканер":
                page = self.scanner_page
            elif name == "Этикетка":
                page = self.ean_page
            else:
                page = PlaceholderPage(name, self)
            self.pages[name] = page
            self.stack.addWidget(page)

        self._nav_buttons["Этикетки DataMatrix"].setChecked(True)
        self.stack.setCurrentWidget(self.dm_page)
        QTimer.singleShot(
            0, lambda: self._place_nav_accent("Этикетки DataMatrix"))

        self._apply_theme()
        self._build_menu()
        self._updates = UpdateManager(self, self)
        self._rust_installer = RustInstaller(self, self)
        QTimer.singleShot(1500, lambda: self._updates.check(False))
        QTimer.singleShot(2500, lambda: show_update_result(self))
        refresh_uninstall_entry()
        try:
            import updater
            threading.Thread(
                target=updater.fix_shortcut_at_startup, daemon=True).start()
        except Exception:
            pass
        geometry = self.settings.get("qt_window_geometry")
        if isinstance(geometry, str) and geometry:
            try:
                self.restoreGeometry(bytes.fromhex(geometry))
            except ValueError:
                pass
        self._ensure_on_screen()

    def _ensure_on_screen(self) -> None:
        """Окно должно открываться целиком, а не обрезанным краем экрана."""
        screens = QGuiApplication.screens()
        if not screens:
            return
        frame = self.frameGeometry()
        for screen in screens:
            if screen.availableGeometry().contains(frame):
                return
        screen = self.screen() or QGuiApplication.primaryScreen() or screens[0]
        area = screen.availableGeometry()
        x, y, width, height = fit_on_screen(
            frame.x(), frame.y(), self.width(), self.height(),
            area.x(), area.y(), area.width(), area.height(),
            self.minimumWidth(), self.minimumHeight())
        self.resize(width, height)
        self.move(x, y)

    def _build_sidebar(self, parent: QWidget) -> QWidget:
        sidebar = QFrame(parent)
        sidebar.setObjectName("Card")
        # Ширина панели — по самой длинной подписи пункта: иначе текст
        # обрезается при добавлении новых разделов.
        from PySide6.QtGui import QFont, QFontMetrics

        metrics = QFontMetrics(QFont("Segoe UI", 9))
        longest = max(
            metrics.horizontalAdvance(" " + NAV_SHORT.get(name, name))
            for name in NAV_ITEMS
        )
        sidebar.setFixedWidth(longest + 58)
        sidebar.setSizePolicy(QSizePolicy.Policy.Fixed,
                              QSizePolicy.Policy.Maximum)
        layout = QVBoxLayout(sidebar)
        layout.setContentsMargins(8, 8, 8, 10)
        layout.setSpacing(6)

        brand = QHBoxLayout()
        brand.setSpacing(6)
        logo = QLabel(sidebar)
        logo_path = _logo_path()
        if logo_path is not None:
            logo.setPixmap(QPixmap(str(logo_path)).scaled(
                24, 24, Qt.AspectRatioMode.KeepAspectRatio,
                Qt.TransformationMode.SmoothTransformation))
        brand.addWidget(logo)
        title = QLabel("DC Tools", sidebar)
        title.setStyleSheet("font-size: 11pt; font-weight: 700;")
        brand.addWidget(title, 1)

        self.theme_button = QToolButton(sidebar)
        self.theme_button.setObjectName("ThemeButton")
        self.theme_button.setToolTip(f"Тема: {THEME_LABELS[self.theme]}")
        self.theme_button.setIconSize(QSize(18, 18))
        self.theme_button.setIcon(
            icon(THEME_ICONS[self.theme], palette(self.theme).text))
        self.theme_button.setFixedSize(30, 30)
        self.theme_button.setAutoRaise(True)
        self.theme_button.setCursor(Qt.CursorShape.PointingHandCursor)
        self.theme_button.clicked.connect(self._cycle_theme)
        self.theme_check = self.theme_button
        brand.addWidget(self.theme_button)

        # Папка сохранения: одна настройка на всё приложение.
        self.folder_button = QToolButton(sidebar)
        self.folder_button.setObjectName("ThemeButton")
        self.folder_button.setIconSize(QSize(18, 18))
        self.folder_button.setFixedSize(30, 30)
        self.folder_button.setAutoRaise(True)
        self.folder_button.setCursor(Qt.CursorShape.PointingHandCursor)
        self.folder_button.setIcon(icon("folder", palette(self.theme).text))
        self.folder_button.clicked.connect(self._choose_output_dir)
        brand.addWidget(self.folder_button)
        self._refresh_output_dir_hint()
        layout.addLayout(brand)
        layout.addSpacing(2)

        self._nav_group = QButtonGroup(self)
        self._nav_group.setExclusive(True)
        self._nav_buttons: dict[str, QPushButton] = {}
        self._nav_accents: dict[str, QFrame] = {}
        for index, name in enumerate(NAV_ITEMS):
            button = QPushButton(" " + NAV_SHORT.get(name, name), sidebar)
            button.setObjectName("Nav")
            button.setToolTip(name)
            button.setStyleSheet("font-size: 9pt;")
            button.setIcon(icon(NAV_ICONS.get(name, "dot"), palette(self.theme).text))
            button.setIconSize(QSize(17, 17))
            button.setCheckable(True)
            button.setCursor(Qt.CursorShape.PointingHandCursor)
            button.clicked.connect(lambda _c=False, i=index: self._select_page(i))
            self._nav_group.addButton(button, index)
            self._nav_buttons[name] = button
            accent = QFrame(button)
            accent.setObjectName("NavAccent")
            accent.setFixedSize(3, 18)
            accent.hide()
            self._nav_accents[name] = accent
            layout.addWidget(button)

        return sidebar

    def _select_page(self, index: int) -> None:
        self.stack.setCurrentIndex(index)
        if 0 <= index < len(NAV_ITEMS):
            name = NAV_ITEMS[index]
            button = self._nav_buttons.get(name)
            if button is not None:
                button.setChecked(True)
            self._place_nav_accent(name)

    def _place_nav_accent(self, name: str) -> None:
        for accent in self._nav_accents.values():
            accent.hide()
        button = self._nav_buttons.get(name)
        accent = self._nav_accents.get(name)
        if button is None or accent is None:
            return
        accent.setGeometry(0, (button.height() - accent.height()) // 2,
                           accent.width(), accent.height())
        accent.raise_()
        accent.show()

    def _choose_output_dir(self) -> None:
        """Выбор папки сохранения для всех файлов приложения."""
        folder = QFileDialog.getExistingDirectory(
            self, "Папка для сохранения файлов",
            str(paths.output_dir(self.settings)))
        if not folder:
            return
        paths.set_output_dir(self.settings, folder)
        self._refresh_output_dir_hint()
        log_event(f"Папка сохранения: {folder}")

    def _refresh_output_dir_hint(self) -> None:
        folder = paths.output_dir(self.settings)
        self.folder_button.setToolTip(
            f"Папка сохранения: {folder}\nНажмите, чтобы выбрать другую")

    def _cycle_theme(self) -> None:
        index = THEME_ORDER.index(self.theme) if self.theme in THEME_ORDER else 0
        self._set_theme(THEME_ORDER[(index + 1) % len(THEME_ORDER)])

    def _set_theme(self, theme: str) -> None:
        if theme not in THEME_ORDER:
            theme = "sapphire"
        self.theme = theme
        self.dark = theme in ("sapphire", "graphite", "aurora")
        if hasattr(self, "theme_button"):
            self.theme_button.setIcon(
                icon(THEME_ICONS[theme], palette(theme).text))
            self.theme_button.setToolTip(f"Тема: {THEME_LABELS[theme]}")
        action = getattr(self, "_theme_actions", {}).get(theme)
        if action is not None:
            action.setChecked(True)
        self._apply_theme()
        self.settings.store({"theme": theme, "dark_mode": self.dark})

    def _toggle_theme(self, dark: bool) -> None:
        self._set_theme("sapphire" if dark else "sapphire-light")

    def _apply_theme(self) -> None:
        app = QApplication.instance()
        if app is not None:
            app.setStyleSheet(stylesheet(self.theme))
        self._refresh_nav_icons()
        self._refresh_button_icons()

    def _refresh_button_icons(self) -> None:
        p = palette(self.theme)
        for button in self.findChildren(QPushButton):
            role = button.objectName()
            color = p.accent_text if role in ("Primary", "Success") else p.text
            retint(button, color)

    def _refresh_nav_icons(self) -> None:
        if not hasattr(self, "_nav_buttons"):
            return
        color = palette(self.theme).text
        for name, button in self._nav_buttons.items():
            button.setIcon(icon(NAV_ICONS.get(name, "dot"), color))

    def _build_menu(self) -> None:
        bar = self.menuBar()

        file_menu = bar.addMenu("Файл")
        act = QAction("Открыть папку результатов", self)
        act.triggered.connect(self._open_results_folder)
        file_menu.addAction(act)
        file_menu.addSeparator()
        act = QAction("Экспорт настроек…", self)
        act.triggered.connect(self._export_settings)
        file_menu.addAction(act)
        act = QAction("Импорт настроек…", self)
        act.triggered.connect(self._import_settings)
        file_menu.addAction(act)
        file_menu.addSeparator()
        act = QAction("Выход", self)
        act.setShortcut("Ctrl+Q")
        act.triggered.connect(self.close)
        file_menu.addAction(act)

        tools_menu = bar.addMenu("Инструменты")
        act = QAction("Открыть журнал", self)
        act.triggered.connect(lambda: self._select_page(NAV_ITEMS.index("Журнал")))
        tools_menu.addAction(act)
        act = QAction("Очистить журнал", self)
        act.triggered.connect(self.journal_page._clear)
        tools_menu.addAction(act)
        act = QAction("Открыть папку программы", self)
        act.triggered.connect(self._open_program_folder)
        tools_menu.addAction(act)
        tools_menu.addSeparator()
        act = QAction("Сообщить об ошибке (MAX)", self)
        act.triggered.connect(self._open_max)
        tools_menu.addAction(act)

        view_menu = bar.addMenu("Вид")
        self._theme_actions: dict[str, QAction] = {}
        self._theme_group = QActionGroup(self)
        self._theme_group.setExclusive(True)
        for theme in THEME_ORDER:
            act = QAction(THEME_LABELS[theme], self)
            act.setCheckable(True)
            act.setChecked(theme == self.theme)
            act.triggered.connect(
                lambda _checked=False, name=theme: self._set_theme(name))
            self._theme_group.addAction(act)
            view_menu.addAction(act)
            self._theme_actions[theme] = act
        self._dark_action = self._theme_actions["sapphire"]

        scanner_menu = bar.addMenu("Сканер")
        act = QAction("Перейти к сканеру", self)
        act.triggered.connect(lambda: self._select_page(NAV_ITEMS.index("Сканер")))
        scanner_menu.addAction(act)
        act = QAction("Обновить список портов", self)
        act.triggered.connect(self.scanner_page._refresh_ports)
        scanner_menu.addAction(act)

        help_menu = bar.addMenu("Справка")
        act = QAction("О программе", self)
        act.triggered.connect(self._show_about)
        help_menu.addAction(act)
        act = QAction("Проверить обновления", self)
        act.triggered.connect(lambda: self._updates.check(True))
        help_menu.addAction(act)
        act = QAction("Скачать DCTools Rust…", self)
        act.triggered.connect(lambda: self._rust_installer.start())
        help_menu.addAction(act)
        act = QAction("Страница загрузки", self)
        act.triggered.connect(open_release_page)
        help_menu.addAction(act)
        act = QAction("GitHub", self)
        act.triggered.connect(
            lambda: QDesktopServices.openUrl(
                QUrl("https://github.com/dreamlowa/DCTools")))
        help_menu.addAction(act)

    def _open_results_folder(self) -> None:
        last = self.settings.get("last_dir") or self.settings.get("last_output_dir")
        folder = Path(last) if isinstance(last, str) and last else Path.home()
        QDesktopServices.openUrl(QUrl.fromLocalFile(str(folder)))

    def _open_program_folder(self) -> None:
        QDesktopServices.openUrl(QUrl.fromLocalFile(str(app_base_dir())))

    def _open_max(self) -> None:
        QDesktopServices.openUrl(QUrl("https://max.ru"))
        log_event("Открыт мессенджер MAX.")

    def _export_settings(self) -> None:
        path, _ = QFileDialog.getSaveFileName(
            self, "Экспорт настроек", str(Path.home() / "DCTools_settings.json"),
            "JSON (*.json)")
        if not path:
            return
        try:
            text = config_path().read_text(encoding="utf-8")
            Path(path).write_text(text, encoding="utf-8")
        except OSError as exc:
            QMessageBox.warning(self, "Экспорт", f"Не удалось сохранить: {exc}")
            return
        QMessageBox.information(self, "Экспорт", f"Настройки сохранены:\n{path}")

    def _import_settings(self) -> None:
        path, _ = QFileDialog.getOpenFileName(
            self, "Импорт настроек", str(Path.home()), "JSON (*.json)")
        if not path:
            return
        try:
            data = json.loads(Path(path).read_text(encoding="utf-8"))
        except (OSError, ValueError) as exc:
            QMessageBox.warning(self, "Импорт", f"Не удалось прочитать файл: {exc}")
            return
        if not isinstance(data, dict):
            QMessageBox.warning(self, "Импорт", "Файл настроек повреждён.")
            return
        self.settings.store(data)
        QMessageBox.information(
            self, "Импорт",
            "Настройки импортированы. Перезапустите программу, чтобы "
            "применить их полностью.")

    def _show_about(self) -> None:
        QMessageBox.about(
            self, "О программе",
            f"<b>DC Tools {APP_VERSION}</b><br>"
            "PDF → CSV, этикетки DataMatrix «Честного знака», печать, "
            "сканер и журнал операций.<br><br>"
            "ООО «Дельфин центр»<br>"
            "Интерфейс: PySide6 (Qt 6)")

    def closeEvent(self, event) -> None:  # noqa: N802
        try:
            self.dm_page.save_settings()
            self.settings.store({
                "qt_window_geometry": bytes(self.saveGeometry()).hex(),
            })
        except Exception:
            pass
        super().closeEvent(event)
