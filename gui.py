from __future__ import annotations

import json
import os
import queue
import sys
import threading
import time
import calendar
from pathlib import Path
import tkinter as tk
from tkinter import filedialog, messagebox, scrolledtext, ttk

try:  # современная тема Windows 11; без пакета приложение работает как раньше
    import sv_ttk
except Exception:  # pragma: no cover - зависит от окружения
    sv_ttk = None

from icons import ACTION_ICONS, NAV_ICONS, icon_photo as icon_image

from version import APP_VERSION
from updater import check_for_update, is_newer, run_self_update

from converter import (
    ConversionCancelled,
    ConversionError,
    MarkingCode,
    apply_escape_mode,
    decode_pdf,
    full_code_str,
    generate_codes_pdf,
    generate_label_pdf,
    gtin_check_digit_is_valid,
    print_pdf_windows,
    validate_codes,
    write_codes_csv,
    write_codes_xlsx,
)
from converter_utils import (
    FORMAT_LABELS,
    CONV_SUPPORTED,
    convert as convert_file,
    unique_target as conv_unique_target,
    ext_from_src_label,
    ext_from_dst_label,
    gs1_check_digit,
)
from label_dates import normalize_date, validate_date_text
from label_specs import (
    dm_scale_for,
    float_or_none,
    parse_label_size,
    sizes_for_group,
)
from secret_obfuscator import (
    decrypt_secret,
    encrypt_secret,
    load_or_create_key,
)


def _safe_startfile(path: str) -> None:
    """Безопасно открывает файл/папку системным обработчиком."""
    try:
        os.startfile(path)  # type: ignore[attr-defined]
    except Exception:
        pass


# Кастомные стили кнопок (цветные) — не должны перетираться в серый TButton
# при перекраске темы в _refresh_style.
_CUSTOM_BUTTON_STYLES = (
    "Accent.TButton",
    "Info.TButton",
    "Warn.TButton",
    "Danger.TButton",
    "Neutral.TButton",
)


# Цветовые палитры кнопок для тёмной и светлой темы (акцентные стили).
# Используются классом RoundedButton (закруглённые кнопки).
# Строгий вид: все кнопки серые, без цвета (зелёный/синий/оранжевый/красный
# убраны по желанию владельца, v1.9.43).
_BTN_COLORS = {
    "Accent": {"dark_bg": "#444444", "active_bg": "#3c3c3c", "pressed_bg": "#343434"},
    "Info": {"dark_bg": "#5a5a5a", "active_bg": "#4e4e4e", "pressed_bg": "#434343"},
    "Warn": {"dark_bg": "#707070", "active_bg": "#616161", "pressed_bg": "#545454"},
    "Danger": {"dark_bg": "#333333", "active_bg": "#2b2b2b", "pressed_bg": "#242424"},
    "Neutral": {"dark_bg": "#767676", "active_bg": "#686868", "pressed_bg": "#5c5c5c"},
}

# Кеш готовых «пилюль» кнопок: (ширина, высота, радиус, цвет) → PhotoImage.
# Без него каждая перерисовка кнопки заново считала Pillow-скругление.
_PILL_CACHE: dict[tuple[int, int, int, str], object] = {}

# Шрифт подписи кнопок и кеш ширин: объект Font создаётся один раз, иначе
# каждая перерисовка 40+ кнопок заново строила шрифт и мерила текст.
_BTN_FONT = ("Segoe UI", 9, "bold")
_MEASURE_CACHE: dict[str, int] = {}
_FONT_OBJ = None


def _btn_text_width(text: str) -> int:
    """Ширина подписи кнопки в пикселях (шрифт и замер кешируются)."""
    global _FONT_OBJ
    cached = _MEASURE_CACHE.get(text)
    if cached is not None:
        return cached
    try:
        from tkinter import font as tkfont

        if _FONT_OBJ is None:
            _FONT_OBJ = tkfont.Font(font=_BTN_FONT)
        width = _FONT_OBJ.measure(text)
    except Exception:
        width = len(text) * 7
    _MEASURE_CACHE[text] = width
    return width


# ---------------------------------------------------------------------------
# Дизайн-темы: Sun Valley (sv-ttk) + все оформления ttkbootstrap.
# Каждая тема — словарь палитры; _apply_theme перекрашивает ttk-стили под неё.
# Ключи: name(подпись в меню), dark(тёмная ли тема), bg/panel/field/fgmuted,
#        accent/selected, radius(радиус скругления кнопок), grad(градиент фона,
#        список цветов — рисуется на Canvas за страницами).
# ---------------------------------------------------------------------------
DESIGN_THEMES = {
    "sunvalley": {
        "name": "Windows 11 (Sun Valley)",
        "dark": False, "bg": "#f3f3f3", "panel": "#ffffff",
        "field": "#ffffff", "fg": "#1a1a1a", "muted": "#5c5c5c",
        "accent": "#0067c0", "selected": "#e5f1fb", "radius": 8,
        "grad": None, "sv": True,
    },
}

# Дополнительные оформления из ttkbootstrap — пользователь выбирает сам.
# Пакет необязателен: без него в меню остаётся только Sun Valley.
try:  # pragma: no cover - зависит от установленного пакета
    import ttkbootstrap as _tb
    from ttkbootstrap.themes.standard import STANDARD_THEMES as _TB_THEMES
except Exception:
    _tb = None
    _TB_THEMES = {}

for _tb_name, _tb_def in _TB_THEMES.items():
    _c = _tb_def.get("colors", {})
    _is_dark = _tb_def.get("type") == "dark"
    DESIGN_THEMES[f"tb_{_tb_name}"] = {
        "name": _tb_name.capitalize() + (" (тёмная)" if _is_dark else ""),
        "dark": _is_dark,
        "bg": _c.get("bg", "#f0f0f0"), "panel": _c.get("bg", "#f0f0f0"),
        "field": _c.get("inputbg", "#ffffff"), "fg": _c.get("fg", "#000000"),
        "muted": _c.get("secondary", "#666666"), "accent": _c.get("primary", "#0d6efd"),
        "selected": _c.get("selectbg", "#e4e9f0"), "radius": 6, "grad": None,
        "tb": _tb_name,
    }

DEFAULT_THEME_KEY = "sunvalley"


def clipboard_attachments() -> list[Path]:
    """Вложения из буфера обмена: скопированные файлы или скриншот.

    Скриншот сохраняется в %TEMP%\\dctools_feedback как PNG и возвращается
    путём к файлу — его можно приложить к сообщению об ошибке.
    """
    try:
        from PIL import ImageGrab

        data = ImageGrab.grabclipboard()
    except Exception:
        return []
    if data is None:
        return []
    if isinstance(data, list):
        return [Path(item) for item in data if Path(item).is_file()]
    import tempfile
    import time as _time

    out_dir = Path(tempfile.gettempdir()) / "dctools_feedback"
    try:
        out_dir.mkdir(parents=True, exist_ok=True)
        path = out_dir / f"skrin_{_time.strftime('%Y%m%d_%H%M%S')}.png"
        data.save(path)
    except Exception:
        return []
    return [path]


def _theme(key: str) -> dict:
    """Возвращает палитру темы (если ключа нет — стандартная светлая)."""
    return DESIGN_THEMES.get(key, DESIGN_THEMES[DEFAULT_THEME_KEY])


class RoundedButton(tk.Frame):
    """Закруглённая кнопка на основе Canvas.

    Повторяет поведение ttk.Button с цветным стилем (Accent/Info/Warn/Danger/
    Neutral): закруглённый фон, белый текст, состояния active/disabled.
    Автоматически подстраивается под тёмную/светлую тему при вызове set_theme().
    """

    def __init__(self, master, text: str, command=None, style: str = "Accent",
                 radius: int = 7, padding: tuple = (12, 6), width: int = 0,
                 icon: str | None = None, align: str = "center"):
        super().__init__(master)
        self.command = command
        self.style_name = style
        self.radius = radius
        self.padx, self.pady = padding
        self._enabled = True
        self._theme_dark = False
        self._text = text
        self._width = width
        self._icon = icon
        self._align = align
        self._icon_photo = None
        shr = str(master.winfo_class())  # noqa
        self.canvas = tk.Canvas(self, highlightthickness=0, bd=0)
        # Размер канваса задаётся один раз: подпись и иконка уже известны.
        # Повторный configure(width=...) при каждой перерисовке заставлял Tk
        # заново пересчитывать геометрию — интерфейс «дёргался».
        self.canvas.configure(width=self._min_w(), height=30)
        # expand=False: канвас не растягивается сам, иначе закруглённый край
        # выходит за видимую область и обрезается.
        self.canvas.pack(fill="both", expand=False)
        self.canvas.bind("<Configure>", self._on_canvas_configure)
        self._bind_events()
        self.set_theme(False)

    @property
    def palette(self):
        return _BTN_COLORS.get(self.style_name, _BTN_COLORS["Neutral"])

    def set_theme(self, dark: bool, palette: dict | None = None) -> None:
        """Перекрашивает кнопку под тёмную/светлую тему (и её фон).

        Если передан palette, акцентная кнопка берёт цвет из палитры темы и
        внешний фон канваса совпадает с фоном страницы — так главное действие
        остаётся ярким, а углы не сереют в любой выбранной теме.
        """
        self._theme_dark = dark
        base = self.palette["dark_bg"]
        active = self.palette["active_bg"]
        if palette and self.style_name == "Accent":
            accent = palette.get("accent")
            if accent:
                base = active = accent
        bg_outer = "#1f1f1f" if dark else "#f0f0f0"
        if palette:
            bg_outer = palette.get("bg", bg_outer)
        fg = "#ffffff"
        self._bg_outer = bg_outer
        self._cfg = {"base": base, "fg": fg, "active": active}
        self.canvas.configure(bg=bg_outer)
        self._redraw()

    def _bind_events(self) -> None:
        self.canvas.bind("<Button-1>", self._on_click)
        self.canvas.bind("<Enter>", self._on_enter)
        self.canvas.bind("<Leave>", self._on_leave)
        for ev in ("<ButtonRelease-1>",):
            self.canvas.bind(ev, self._on_release)

    def _redraw(self, state: str = "normal") -> None:
        c = self.canvas
        c.delete("all")
        cw = c.winfo_width()
        if cw <= 1:
            cw = self._min_w()
        w = max(cw, self._min_w())
        base = self._cfg["base"] if self._enabled else "#aaaaaa"
        if state == "active" and self._enabled:
            base = self._cfg["active"]
        h = 30
        r = self.radius
        # Внутренний отступ 1px от всех краёв: канвас высотой 30 "видит"
        # пиксели 0..29, поэтому отрисовка за пределами 0..29 обрезается.
        # Сдвигаем всё рисование на 1px внутрь (координаты 1..w-2 / 1..h-2).
        x0, y0 = 1, 1
        x1, y1 = w - 2, h - 2
        w2 = x1 - x0 + 1
        h2 = y1 - y0 + 1
        # Рисуем закруглённый фон через Pillow с суперсэмплингом 4x и
        # сглаживанием LANCZOS — углы получаются гладкими, без «лесенки»
        # (tk.Canvas рисует овалы без антиалиасинга).
        self._photo = self._render_rounded_rect(w2, h2, r, base)
        c.create_image(x0, y0, anchor="nw", image=self._photo)
        # Иконка слева от подписи: блок «иконка + отступ» держит текст правее
        # центра, поэтому вся группа центрируется как единое целое.
        font = _BTN_FONT
        text_w = _btn_text_width(self._text)
        icon_photo = None
        icon_w = 0
        if self._icon:
            icon_photo = icon_image(self._icon, 16, self._cfg["fg"])
            if icon_photo is not None:
                icon_w = 22
        content_w = icon_w + text_w
        if self._align == "left":
            # Пункты рельса прижимаются к левому краю, а не центрируются.
            start_x = x0 + self.padx
        else:
            start_x = x0 + (w2 - content_w) / 2
        cy = (y0 + y1) / 2
        if icon_photo is not None:
            self._icon_photo = icon_photo
            c.create_image(start_x, cy, anchor="w", image=icon_photo)
        c.create_text(start_x + icon_w, cy, anchor="w",
                      text=self._text, fill=self._cfg["fg"], font=font)
        # Размер канваса здесь НЕ меняем: иначе Tk пересчитывает геометрию
        # родителя на каждую перерисовку и кнопки «скачут».
        self._drawn_w = w

    def _on_canvas_configure(self, _e=None) -> None:
        """Перерисовывает кнопку только при реальном изменении ширины.

        При показе страницы Tk присылает <Configure> каждой кнопке; без этой
        проверки переключение разделов перерисовывало по 40+ кнопок впустую.
        """
        # во время переключения страниц (grid_remove + grid) Tk шлёт <Configure>
        # сотням кнопок/канвасов — перерисовывать их в этот момент не нужно,
        # один кадр в конце отрисует актуальное состояние.
        master = self.master
        while master is not None:
            if getattr(master, "_switching_tab", False):
                return
            try:
                master = master.master
            except Exception:
                break
        try:
            width = self.canvas.winfo_width()
        except Exception:
            return
        if width <= 1 or width == getattr(self, "_drawn_w", None):
            return
        self._redraw()

    @staticmethod
    def _render_rounded_rect(w: int, h: int, r: int, color: str):
        """Гладкий закруглённый прямоугольник через Pillow.

        Рисует фигуру в 4 раза крупнее и уменьшает с фильтром LANCZOS —
        так края получаются сглаженными (антиалиасинг), в отличие от
        примитивов tk.Canvas. Готовые картинки кешируются по размеру/радиусу/
        цвету: переключение страниц и тем не пересчитывает их заново.
        """
        from PIL import Image, ImageDraw, ImageTk
        key = (w, h, r, color)
        cached = _PILL_CACHE.get(key)
        if cached is not None:
            return cached
        scale = 4
        ww, hh = w * scale, h * scale
        img = Image.new("RGBA", (ww, hh), (0, 0, 0, 0))
        d = ImageDraw.Draw(img)
        d.rounded_rectangle([0, 0, ww - 1, hh - 1], radius=r * scale, fill=color)
        img = img.resize((w, h), Image.LANCZOS)
        photo = ImageTk.PhotoImage(img)
        if len(_PILL_CACHE) > 240:
            _PILL_CACHE.clear()
        _PILL_CACHE[key] = photo
        return photo

    def _min_w(self) -> int:
        return _btn_text_width(self._text) + self.padx * 2 + 8 + (22 if self._icon else 0)

    def _on_click(self, _e=None) -> None:
        if not self._enabled:
            return
        self._redraw("active")
        if self.command:
            self.command()

    def _on_release(self, _e=None) -> None:
        if self._enabled:
            self._redraw("normal")

    def _on_enter(self, _e=None) -> None:
        if self._enabled:
            self._redraw("active")

    def _on_leave(self, _e=None) -> None:
        if self._enabled:
            self._redraw("normal")

    def set_enabled(self, enabled: bool) -> None:
        self._enabled = bool(enabled)
        self._redraw()

    def configure(self, *args, **kwargs):  # частичная совместимость с ttk
        if "text" in kwargs:
            self._text = kwargs.pop("text")
            self._redraw()
        if "state" in kwargs:
            self.set_enabled(str(kwargs.pop("state")) != "disabled")
        if kwargs:
            super().configure(*args, **kwargs)
        return self


def _center_window_over(win, parent=None) -> None:
    """Ставит окно ровно по центру родительского окна (или экрана).

    Общий помощник для всех диалогов и подсказок программы."""
    try:
        win.update_idletasks()
        w = win.winfo_width()
        h = win.winfo_height()
        if w <= 1 or h <= 1:
            w, h = win.winfo_reqwidth(), win.winfo_reqheight()
        if parent is not None and int(parent.winfo_width()) > 1:
            px, py = parent.winfo_rootx(), parent.winfo_rooty()
            pw, ph = parent.winfo_width(), parent.winfo_height()
        else:
            sw, sh = win.winfo_screenwidth(), win.winfo_screenheight()
            px = py = 0
            pw, ph = sw, sh
        x = px + max(0, (pw - w) // 2)
        y = py + max(0, (ph - h) // 2)
        sw, sh = win.winfo_screenwidth(), win.winfo_screenheight()
        x = max(0, min(x, sw - w))
        y = max(0, min(y, sh - h))
        win.geometry(f"+{int(x)}+{int(y)}")
    except Exception:
        pass


def _centered_message(root, kind: str, title: str, message: str,
                      buttons: list[tuple[str, object]]):
    """Модальное окно сообщения по центру главного окна вместо messagebox.

    kind: info / warning / error / question. Возвращает значение выбранной
    кнопки; Esc выбирает последнюю кнопку (как «Нет»/«Отмена»)."""
    win = tk.Toplevel(root)
    win.withdraw()
    win.title(title)
    win.transient(root)
    win.resizable(False, False)
    # Логотип DC Tools в заголовке модального окна (слева сверху).
    try:
        _base = Path(getattr(sys, "_MEIPASS", Path(__file__).resolve().parent))
        _ico = _base / "centrdelfin.ico"
        if _ico.is_file():
            win.iconbitmap(str(_ico))
    except Exception:
        pass
    icon, color = {
        "info": ("ℹ", "#2b6cb0"),
        "warning": ("⚠", "#b7791f"),
        "error": ("✖", "#c53030"),
        "question": ("?", "#2b6cb0"),
    }.get(kind, ("ℹ", "#2b6cb0"))
    body = ttk.Frame(win, padding=(18, 14))
    body.pack(fill="both", expand=True)
    row = ttk.Frame(body)
    row.pack(fill="x")
    ttk.Label(row, text=icon, foreground=color,
              font=("Segoe UI", 16, "bold")).pack(
                  side="left", padx=(0, 10), anchor="n")
    ttk.Label(row, text=message, justify="left",
              wraplength=440).pack(side="left", anchor="w")
    btns = ttk.Frame(body)
    btns.pack(pady=(14, 0))
    result = {"value": buttons[0][1]}

    def choose(value) -> None:
        result["value"] = value
        # освобождаем захват только если он принадлежит ЭТОМУ окну: иначе
        # grab_release() снял бы чужой модальный захват (вложенные диалоги)
        try:
            if win.grab_current() == win:
                win.grab_release()
        except Exception:
            pass
        try:
            win.destroy()
        except Exception:
            pass

    first = None
    for label, value in buttons:
        btn = ttk.Button(btns, text=label,
                         command=lambda v=value: choose(v))
        btn.pack(side="left", padx=4)
        if first is None:
            first = btn
    win.bind("<Return>", lambda _e: choose(result["value"]))
    win.bind("<Escape>", lambda _e: choose(
        buttons[-1][1] if len(buttons) > 1 else buttons[0][1]))
    _center_window_over(win, root)
    # поднимаем диалог поверх главного окна ДО захвата grab: на Windows без
    # этого модальное окно может «прятаться» под родительским и казаться
    # зависшим (баг v1.9.71)
    try:
        win.deiconify()
        win.lift()
        win.focus_force()
    except Exception:
        pass
    if first is not None:
        first.focus_set()
    try:
        win.grab_set()
    except Exception:
        pass
    try:
        win.update_idletasks()
    except Exception:
        pass
    win.wait_window()
    return result["value"]


_CENTERED_DIALOGS_DONE = False


def _install_centered_dialogs(root) -> None:
    """Подменяет стандартные messagebox на окна, отцентрированные по
    главному окну программы."""
    global _CENTERED_DIALOGS_DONE
    if _CENTERED_DIALOGS_DONE:
        return
    _CENTERED_DIALOGS_DONE = True
    import tkinter.messagebox as _mb

    def _show(kind: str):
        def show(title=None, message=None, **_kw):
            _centered_message(root, kind, str(title or ""),
                              str(message or ""), [("OK", "ok")])
            return "ok"
        return show

    def askyesno(title=None, message=None, **_kw):
        return _centered_message(
            root, "question", str(title or ""), str(message or ""),
            [("Да", True), ("Нет", False)]) is True

    def askokcancel(title=None, message=None, **_kw):
        return _centered_message(
            root, "question", str(title or ""), str(message or ""),
            [("OK", True), ("Отмена", False)]) is True

    def askquestion(title=None, message=None, **_kw):
        chosen = _centered_message(
            root, "question", str(title or ""), str(message or ""),
            [("Да", "yes"), ("Нет", "no")])
        return "yes" if chosen == "yes" else "no"

    _mb.showinfo = _show("info")
    _mb.showwarning = _show("warning")
    _mb.showerror = _show("error")
    _mb.askyesno = askyesno
    _mb.askokcancel = askokcancel
    _mb.askquestion = askquestion


def _make_tooltip(widget, text: str):
    """Простая подсказка при наведении курсора на виджет:
    маленькое всплывающее окно с текстом появляется с задержкой и
    скрывается при уходе курсора. Автопозиционируется ниже виджета."""
    tip = tk.Toplevel(widget)
    tip.withdraw()
    tip.overrideredirect(True)
    try:
        tip.attributes("-topmost", True)
    except Exception:
        pass
    tk.Label(
        tip, text=text, justify="left", background="#2b2b2b",
        foreground="#ffffff", relief="solid", borderwidth=1,
        padx=6, pady=3, font=("Segoe UI", 9), wraplength=360,
    ).pack()
    _after = {"id": None}

    def _cancel() -> None:
        if _after["id"] is not None:
            try:
                widget.after_cancel(_after["id"])
            except Exception:
                pass
            _after["id"] = None

    def _show() -> None:
        try:
            tip.deiconify()
            # подсказка открывается по центру главного окна программы
            _center_window_over(tip, widget.winfo_toplevel())
        except Exception:
            pass

    def _schedule(_e=None) -> None:
        _cancel()
        _after["id"] = widget.after(500, _show)

    def _leave(_e=None) -> None:
        _cancel()
        tip.withdraw()

    widget.bind("<Enter>", _schedule)
    widget.bind("<Leave>", _leave)
    return tip


def _float_or_none(s: str):
    """Преобразует строку в число или None, если пусто/не число."""
    return float_or_none(s)


def find_pdf_files(source: Path) -> list[Path]:
    if source.is_file():
        return [source] if source.suffix.lower() == ".pdf" else []
    if source.is_dir():
        return sorted(
            (
                path
                for path in source.rglob("*")
                if path.is_file() and path.suffix.lower() == ".pdf"
            ),
            key=lambda path: str(path).casefold(),
        )
    return []


def allocate_output_paths(pdf_files: list[Path]) -> list[tuple[Path, Path]]:
    """Create unique names for this run; existing CSV files may be overwritten."""
    used_paths: set[str] = set()
    jobs: list[tuple[Path, Path]] = []

    for pdf_path in pdf_files:
        destination = pdf_path.parent
        base_name = f"{pdf_path.stem}_decoded_codes"
        candidate_name = f"{base_name}.csv"
        suffix = 2

        while str(destination / candidate_name).casefold() in used_paths:
            candidate_name = f"{base_name}_{suffix}.csv"
            suffix += 1

        output_path = destination / candidate_name
        used_paths.add(str(output_path).casefold())
        jobs.append((pdf_path, output_path))

    return jobs


def default_combined_output_path(source: Path) -> Path:
    if source.is_dir():
        folder_name = source.name or source.drive.rstrip(":\\/") or "result"
        return source / f"{folder_name}.csv"
    return source.with_suffix(".csv")


CONFIG_NAME = "DCTools_config.json"
LOG_NAME = "DCTools_log.txt"
LEGACY_CONFIG_NAME = "PDFDataMatrixToCSV_config.json"
LEGACY_LOG_NAME = "PDFDataMatrixToCSV_log.txt"


def _app_base_dir() -> Path:
    """Папка рядом с EXE (или с исходниками при запуске из Python)."""
    if getattr(sys, "frozen", False):
        return Path(sys.executable).resolve().parent
    return Path(__file__).resolve().parent


def config_path() -> Path:
    return _app_base_dir() / CONFIG_NAME


def log_file_path() -> Path:
    """Файл журнала операций — рядом с конфигом."""
    return _app_base_dir() / LOG_NAME


def migrate_legacy_files() -> None:
    """Переименовывает файлы старых имён (PDFDataMatrixToCSV_*) в DCTools_*.

    Имена остались с прежнего названия программы; переносим их один раз при
    запуске, чтобы настройки и журнал не потерялись.
    """
    base = _app_base_dir()
    pairs = ((LEGACY_CONFIG_NAME, CONFIG_NAME), (LEGACY_LOG_NAME, LOG_NAME))
    for old_name, new_name in pairs:
        old = base / old_name
        new = base / new_name
        if old.is_file() and not new.exists():
            try:
                old.rename(new)
            except OSError:
                pass


def _split_drop_paths(data: str) -> list[str]:
    import re

    result: list[str] = []
    for m in re.finditer(r"\{([^}]*)\}|(\S+)", data):
        grp = m.group(1) or m.group(2)
        if grp:
            result.append(grp)
    return result


class ConverterGui:
    DATE_FORMATS = ("ММ.ГГГГ", "ММ.ГГ", "ДД.ММ.ГГГГ", "ДД.ММ.ГГ")

    def __init__(self, root: tk.Tk) -> None:
        self.root = root
        self.root.title(f"DC Tools v{APP_VERSION}")
        self.root.geometry("1440x820")
        self.root.minsize(1100, 620)
        self.root.maxsize(2000, 1200)
        self._set_window_icon()

        self.source_var = tk.StringVar()
        self.combined_output_var = tk.StringVar()
        self.merge_csv_var = tk.BooleanVar(value=False)
        self.escape_mode_var = tk.StringVar(value="gs")
        self.dark_var = tk.BooleanVar(value=False)
        self.theme_key = DEFAULT_THEME_KEY
        # авто-тема по времени суток: ночью включается тёмная, днём светлая
        self.auto_theme_var = tk.BooleanVar(value=False)
        self._auto_theme_after_id: str | None = None
        self.scanner_enabled = tk.BooleanVar(value=True)
        self.scanner_mode_var = tk.StringVar(value="keyboard")
        self.scanner_port_var = tk.StringVar(value="")
        self.status_var = tk.StringVar(value="Выберите PDF-файл или папку")

        self.events: queue.Queue[tuple[str, object]] = queue.Queue()
        self.cancel_event = threading.Event()
        self.worker: threading.Thread | None = None
        self.running = False
        self.last_output_dir: str | None = None
        self.last_dir: str | None = None
        self.recent_files: list[str] = []  # последние открытые файлы (для меню)
        self._last_codes: list[MarkingCode] = []
        self._multi_source_files: list[Path] = []
        self.outer: ttk.Frame | None = None
        self.dm_csv_var = tk.StringVar()
        self.dm_pdf_var = tk.StringVar()
        self.dm_label_var = tk.BooleanVar(value=True)
        self.max_token_var = tk.StringVar()
        self.max_user_id_var = tk.StringVar()
        # Сервер отчётности: если задан адрес, отчёты идут через него,
        # а токен MAX хранится на сервере, не у пользователя.
        self.feedback_server_url_var = tk.StringVar()
        self.feedback_server_key_var = tk.StringVar()
        # Мастер-ключ для обфускации секретов в конфиге (DCTools_config.key).
        # Секреты (max_token/max_user_id/feedback_server_key) пишутся не
        # открытым текстом, а через XOR+HMAC — чтобы токен нельзя было
        # прочитать, просто открыв JSON. Это защита от случайного просмотра,
        # а не криптостойкое шифрование: ключ лежит рядом с конфигом.
        self._secret_key = b""
        try:
            self._secret_key = load_or_create_key(config_path())
        except Exception:
            self._secret_key = b""
        self.dm_show_date_var = tk.BooleanVar(value=True)
        self.dm_show_batch_var = tk.BooleanVar(value=True)
        self.dm_show_code_var = tk.BooleanVar(value=True)
        self.dm_show_short_var = tk.BooleanVar(value=False)
        self.dm_status_var = tk.StringVar(value="Выберите CSV или PDF с кодами маркировки")
        self.dm_label_size_var = tk.StringVar(value="25 × 25")
        self.dm_code_pos_var = tk.StringVar(value="По центру")
        self.dm_group_var = tk.StringVar(value="— без группы —")
        self.dm_date_var = tk.StringVar()
        self.dm_batch_var = tk.StringVar()
        self.dm_name_var = tk.StringVar()
        self.dm_bold_name_var = tk.BooleanVar(value=False)
        self.dm_show_expiry_var = tk.BooleanVar(value=True)
        self.dm_bold_date_var = tk.BooleanVar(value=False)
        self.dm_bold_batch_var = tk.BooleanVar(value=False)
        self.dm_bold_code_var = tk.BooleanVar(value=False)
        self.dm_size_name_var = tk.StringVar(value="")
        self.dm_expiry_var = tk.StringVar()
        self.dm_bold_expiry_var = tk.BooleanVar(value=False)
        self.dm_size_expiry_var = tk.StringVar(value="")
        self.dm_size_date_var = tk.StringVar(value="")
        self.dm_size_batch_var = tk.StringVar(value="")
        self.dm_size_code_var = tk.StringVar(value="")
        self.dm_date_format_var = tk.StringVar(value="ММ.ГГГГ")
        self.dm_expiry_format_var = tk.StringVar(value="ММ.ГГГГ")
        self.dm_profile_name_var = tk.StringVar(value="")
        self.quick_code_var = tk.StringVar()
        self.quick_status_var = tk.StringVar(value="Вставьте код маркировки и нажмите «Проверить»")
        self._quick_image_ref: object | None = None
        # --- Конвертер файлов ---
        self.conv_file_var = tk.StringVar()
        self.conv_from_var = tk.StringVar(value="PDF (.pdf)")
        self.conv_to_var = tk.StringVar(value="Word (.docx)")
        # Реальные поддерживаемые конверсии: "Из формата" -> список "В формат".
        # Пользователь не сможет выбрать неработающую пару — выпадающий список
        # «В формат» перестраивается при выборе исходного формата.
        self.conv_supported = CONV_SUPPORTED
        self._profiles: dict[str, dict] = {}
        self._last_generated_pdf: str | None = None
        self._last_generated_pages: int = 0
        self._generating = False

        # --- Вкладка «Этикетка» (EAN-13, дата производства, срок годности, партия) ---
        self.et_gtin_var = tk.StringVar()
        self.et_name_var = tk.StringVar()
        self.et_date_var = tk.StringVar()
        self.et_expiry_var = tk.StringVar()
        self.et_batch_var = tk.StringVar()
        self.et_date_format_var = tk.StringVar(value="ДД.ММ.ГГГГ")
        self.et_expiry_format_var = tk.StringVar(value="ДД.ММ.ГГГГ")
        self.et_size_var = tk.StringVar(value="30 × 20")
        self.et_status_var = tk.StringVar(value="Заполните данные этикетки и нажмите «Печать»")
        self.et_show_gtin_var = tk.BooleanVar(value=True)
        # состояние всплывающей подсказки GTIN: окно, отложенный показ, скрытие
        self._et_gtin_help_win = None
        self._et_gtin_help_job = None
        self._et_gtin_help_hide_job = None
        self.et_bold_name_var = tk.BooleanVar(value=False)
        self.et_bold_date_var = tk.BooleanVar(value=False)
        self.et_bold_expiry_var = tk.BooleanVar(value=False)
        self.et_bold_batch_var = tk.BooleanVar(value=False)
        self.et_size_name_var = tk.StringVar(value="5")
        self.et_size_date_var = tk.StringVar(value="5")
        self.et_size_expiry_var = tk.StringVar(value="5")
        self.et_size_batch_var = tk.StringVar(value="5")
        self.et_heading_var = tk.StringVar()
        self.et_zoom_var = tk.BooleanVar(value=False)
        self._et_preview_image: object | None = None

        # рамки-держатели подписей ошибок дат — фон обновляется вместе с темой
        self._error_holders: list[tk.Frame] = []
        # скачанное, но ещё не установленное обновление
        self._pending_update_path: str | None = None
        self._pending_update_version: str = ""
        self._pending_update_url: str = ""
        # периодическая фоновая проверка обновлений: id таймера и версия,
        # о которой уже уведомили (чтобы не спамить одним тостом)
        self._update_check_after_id: str | None = None
        self._notified_update_version: str = ""
        # планировщик _drain_events: id таймера и флаг остановки при закрытии
        self._drain_after_id: str | None = None
        self._events_closed: bool = False
        # после неудачного обновления не предлагаем его повторно в этом запуске
        self._update_failed_this_session: bool = False
        # буфер последних файлов: загруженные и сгенерированные
        self.recent_loaded: list[str] = []
        self.recent_generated: list[str] = []

        migrate_legacy_files()
        self._load_config()
        self._archive_log_if_large()
        self._build_menu()
        self._build_ui()
        self._select_tab("PDF → CSV")
        self._apply_theme()
        self._setup_dnd()
        self._setup_hotkeys()
        # авто-тема по времени суток: если включена в конфиге — применяем и
        # запускаем периодическую проверку времени
        if self.auto_theme_var.get():
            try:
                self._apply_auto_theme_now()
                self._schedule_auto_theme_check()
            except Exception:
                pass
        self._update_output_controls()
        # старый конфиг с открытыми секретами — сразу пересохраняем
        # зашифрованным, чтобы токен не остался в файле после обновления
        if getattr(self, "_secrets_need_resave", False):
            try:
                self._save_config()
            except Exception:
                pass
            self._secrets_need_resave = False
        self.root.protocol("WM_DELETE_WINDOW", self._on_close)
        self.root.after(100, self._drain_events)
        self.root.after(200, self._enable_copy_menus)
        self.root.after(1500, self._check_updates_automatic)

    def _set_window_icon(self) -> None:
        base_dir = Path(getattr(sys, "_MEIPASS", Path(__file__).resolve().parent))
        icon_path = base_dir / "centrdelfin.ico"
        if icon_path.is_file():
            try:
                self.root.iconbitmap(str(icon_path))
            except tk.TclError:
                pass

    def _page_is_visible(self, tab_text: str) -> bool:
        """Видна ли сейчас страница (не скрыта через grid_remove)."""
        if not hasattr(self, "pages"):
            return False
        if getattr(self, "_current_page", None) != tab_text:
            return False
        page = self.pages.get(tab_text)
        if page is None:
            return False
        try:
            return bool(page.winfo_ismapped())
        except Exception:
            return False

    def _build_menu(self) -> None:
        """Создаёт верхнее меню (шапку) окна: Файл, Вид, Справка с обновлениями."""
        menubar = tk.Menu(self.root, tearoff=0)

        file_menu = tk.Menu(menubar, tearoff=0)
        file_menu.add_command(label="Открыть PDF с этикетками", command=self._open_dm_pdf)
        file_menu.add_command(label="Открыть папку с результатами", command=self._open_output_folder)
        file_menu.add_separator()
        file_menu.add_command(label="Экспорт настроек…", command=self._export_settings)
        file_menu.add_command(label="Импорт настроек…", command=self._import_settings)
        file_menu.add_separator()
        self.recent_menu = tk.Menu(file_menu, tearoff=0)
        file_menu.add_cascade(label="Недавние файлы", menu=self.recent_menu)
        self._refresh_recent_menu()
        file_menu.add_separator()
        file_menu.add_command(label="Выход", command=self._on_close)
        menubar.add_cascade(label="Файл", menu=file_menu)

        tools_menu = tk.Menu(menubar, tearoff=0)
        tools_csv = tk.Menu(tools_menu, tearoff=0)
        tools_csv.add_command(label="PDF → CSV", command=self._start)
        tools_csv.add_command(label="Остановить", command=self._stop)
        tools_csv.add_command(label="Открыть папку", command=self._open_output_folder)
        tools_csv.add_command(label="Выгрузить Excel", command=self._export_excel)
        tools_menu.add_cascade(label="PDF → CSV", menu=tools_csv)
        tools_dm = tk.Menu(tools_menu, tearoff=0)
        tools_dm.add_command(label="Сгенерировать", command=self._generate_dm_pdf)
        tools_dm.add_command(label="Печать", command=self._print_dm_pdf)
        tools_dm.add_command(label="Экспорт PNG", command=self._export_dm_png)
        tools_dm.add_command(label="Открыть папку", command=self._open_dm_output_folder)
        tools_dm.add_separator()
        tools_dm.add_command(label="Сохранить шаблон…", command=self._save_profile_dialog)
        self._tools_profiles_menu = tk.Menu(tools_dm, tearoff=0)
        tools_dm.add_cascade(label="Шаблоны (применить)", menu=self._tools_profiles_menu)
        tools_dm.add_command(label="Загрузить шаблон…", command=self._load_profile_dialog)
        self._refresh_tools_profiles_menu()
        tools_menu.add_cascade(label="Этикетки DataMatrix", menu=tools_dm)
        tools_menu.add_separator()
        tools_menu.add_command(label="Слияние CSV (дедупликация)…",
                               command=self._merge_csv_dialog)
        tools_menu.add_command(label="Excel-дашборд по партии…",
                               command=self._dashboard_dialog)
        tools_menu.add_command(label="Автомониторинг папки…",
                               command=self._watch_folder_dialog)
        tools_menu.add_command(label="Остановить автомониторинг",
                               command=self._watch_folder_stop)
        tools_menu.add_separator()
        tools_menu.add_command(label="Отчёт о печати за день…",
                               command=self._print_report_dialog)
        menubar.add_cascade(label="Инструменты", menu=tools_menu)

        scanner_menu = tk.Menu(menubar, tearoff=0)
        scanner_menu.add_checkbutton(
            label="Приём сканера", variable=self.scanner_enabled,
            command=self._apply_scanner_enabled)
        scanner_menu.add_command(label="Настройки и проверка…",
                                 command=self._show_scanner_check)
        scanner_menu.add_separator()
        scanner_menu.add_command(label="Журнал диагностики…",
                                 command=self._show_scanner_diag)
        scanner_menu.add_command(label="Служебные штрихкоды MERTECH…",
                                 command=self._show_scanner_barcodes)
        menubar.add_cascade(label="Сканер", menu=scanner_menu)

        view_menu = tk.Menu(menubar, tearoff=0)
        view_menu.add_checkbutton(label="Тёмная тема", variable=self.dark_var,
                                  command=self._on_manual_theme_change)
        self._view_menu = view_menu
        self._dark_toggle_index = view_menu.index("end")
        view_menu.add_separator()
        view_menu.add_checkbutton(label="Авто-тема (по времени суток)",
                                  variable=self.auto_theme_var,
                                  command=self._on_auto_theme_toggle)
        view_menu.add_separator()
        # Вместо отдельного подменю «Тема» — подпись-заголовок и список тем
        # сразу в меню «Вид»: так до них один клик, а не два.
        view_menu.add_command(label="Темы оформления", state="disabled")
        self._theme_var = tk.StringVar(value=self.theme_key)
        for _num, (_key, _theme) in enumerate(DESIGN_THEMES.items(), start=1):
            view_menu.add_radiobutton(
                label=f"{_num}. {_theme['name']}", variable=self._theme_var,
                value=_key, command=self._apply_theme)
        menubar.add_cascade(label="Вид", menu=view_menu)

        help_menu = tk.Menu(menubar, tearoff=0)
        help_menu.add_command(label="Проверить обновления", command=self._check_updates_manual)
        help_menu.add_separator()
        help_menu.add_command(label="Сообщить об ошибке", command=self._open_feedback_dialog)
        help_menu.add_command(
            label="Предложить улучшение",
            command=lambda: self._open_feedback_dialog("Предложение"),
        )
        help_menu.add_separator()
        help_menu.add_command(
            label="Скачать установщик…",
            command=self._download_installer,
        )
        help_menu.add_command(
            label="Скачать DCTools Rust…",
            command=self._download_rust_installer,
        )
        help_menu.add_command(label="О программе", command=self._show_about)
        menubar.add_cascade(label="Справка", menu=help_menu)
        menubar.add_command(label="MAX", command=self._open_max)

        self.root.config(menu=menubar)

    def _open_github_issue(self, kind: str) -> None:
        """Открывает в браузере страницу GitHub Issues репозитория DCTools
        с предзаполненным типом (bug или feature) в теле.”

        kind: "bug" — «Сообщить об ошибке», "feature" — «Предложить улучшение».
        """
        import webbrowser
        repo_owner = "dreamlowa"
        repo_name = "DCTools"
        issue_url = f"https://github.com/{repo_owner}/{repo_name}/issues"
        try:
            webbrowser.open(issue_url)
        except Exception as exc:
            import tkinter.messagebox as _mb
            _mb.showerror("Ошибка", f"Не удалось открыть браузер:\n{exc}")
        # лог в журнал
        label = "ошибке" if kind == "bug" else "улучшении"
        self._global_log(f"Открыта страница обращения: сообщить об {label}.")

    def _open_max(self) -> None:
        """Открывает мессенджер MAX — туда уходят сообщения из формы."""
        import webbrowser
        try:
            webbrowser.open("https://max.ru")
        except Exception as exc:
            import tkinter.messagebox as _mb
            _mb.showerror("Ошибка", f"Не удалось открыть браузер:\n{exc}")
        self._global_log("Открыт мессенджер MAX.")

    def _show_about(self) -> None:
        """Показывает окно «О программе»: версия и журнал изменений."""
        win = tk.Toplevel(self.root)
        self._add_dialog_logo(win)
        win.title("О программе")
        win.resizable(False, False)
        win.transient(self.root)
        win.grab_set()

        title = f"DC Tools\nверсия {APP_VERSION}"
        desc = ("Конвертация кодов маркировки GS1 DataMatrix «Честный знак»:\n"
                "PDF → CSV и этикетки DataMatrix из CSV или PDF.")

        header = tk.Label(win, text=title, font=("Arial", 12, "bold"),
                          justify="center")
        header.pack(pady=(12, 0), padx=16)
        info = tk.Label(win, text=desc, font=("Arial", 9),
                        justify="center", fg="#555555")
        info.pack(pady=(4, 8), padx=16)

        tk.Label(win, text="Изменения по версиям:", font=("Arial", 9, "bold")
                 ).pack(anchor="w", padx=16)
        text = scrolledtext.ScrolledText(
            win, wrap="word", width=70, height=14, font=("Consolas", 9))
        text.pack(padx=16, pady=(4, 8))
        text.insert("1.0", self._changelog_text())
        text.configure(state="disabled")

        self._rbtn(win, text="Закрыть", command=win.destroy,
                   style="Neutral", padding=(14, 6)).pack(pady=(0, 12))
        self._theme_dialog(win)

    @staticmethod
    def _changelog_text() -> str:
        """Текст журнала изменений для окна «О программе».

        Читает актуальный журнал из CHANGELOG.md (упаковывается в EXE рядом
        с программой). Если файл недоступен — возвращает встроенный текст.
        """
        import sys as _sys
        base = Path(getattr(_sys, "_MEIPASS", Path(__file__).resolve().parent))
        for cand in (base / "CHANGELOG.md", Path(__file__).resolve().parent / "CHANGELOG.md"):
            try:
                if cand.is_file():
                    txt = cand.read_text(encoding="utf-8").strip()
                    if txt:
                        return txt
            except Exception:
                continue
        return (
            "Текущая версия — см. «Обновления» (поддержка сканера штрихкодов\n"
            "в клавиатурном режиме: код из любого поля + Enter → проверка).\n"
            "\n"
            "v1.2.0 — верхнее меню «Справка → О программе» с версией и журналом изменений.\n"
            "\n"
            "v1.1.1 — исправлено «Не найден zint.exe» (zint упакован в EXE);\n"
            "        версия в заголовке окна и в свойствах EXE.\n"
            "\n"
            "v1.1.0 — дизайнер этикеток, проверка кодов, предпросмотр,\n"
            "        профили, печать, прогресс-бар.\n"
            "\n"
            "v1.0.0 — первая версия: PDF → CSV, этикетки с DataMatrix.\n"
        )

    def _download_installer(
        self,
        url: str | None = None,
        *,
        default_name: str = "dctools_setup.exe",
        window_title: str = "Скачать установщик DC Tools",
        subtitle: str = "Последняя версия с GitHub",
        initial_dir: str | None = None,
        destination: str | Path | None = None,
    ) -> None:
        """Пункт «Справка → Скачать установщик…»: реально скачивает
        dctools_setup.exe из последнего релиза GitHub на диск, без браузера.

        Ссылка ведёт на ассет dctools_setup.exe в последнем релизе, поэтому
        всегда отдаёт актуальную версию установщика. После загрузки предлагает
        открыть папку или запустить установщик. Параметрами пользуется пункт
        «Скачать DCTools Rust…» — тот же диалог для установщика Rust-версии."""
        from updater import download_file
        if not url:
            url = ("https://github.com/dreamlowa/DCTools/releases/latest/download/"
                   "dctools_setup.exe")
        # спрашиваем, куда сохранить
        default_dir = (
            initial_dir
            or self.last_dir
            or self.last_output_dir
            or str(Path.home())
        )
        if destination is not None:
            dest = str(destination)
        else:
            dest = filedialog.asksaveasfilename(
                title=window_title,
                initialdir=default_dir if os.path.isdir(default_dir) else str(Path.home()),
                initialfile=default_name,
                defaultextension=".exe",
                filetypes=(("Установщик", "*.exe"), ("All files", "*.*")),
            )
        if not dest:
            return
        try:
            self._remember_dir(str(Path(dest).parent))
        except Exception:
            pass
        dest_path = Path(dest)

        dlg = tk.Toplevel(self.root)
        self._add_dialog_logo(dlg)
        dlg.title(window_title)
        dlg.transient(self.root)
        dlg.resizable(False, False)
        dlg.protocol("WM_DELETE_WINDOW", lambda: None)
        body = ttk.Frame(dlg, padding=18)
        body.pack(fill="both", expand=True)
        ttk.Label(body, text=window_title,
                  font=("Segoe UI", 11, "bold")).pack(anchor="w")
        ttk.Label(body, text=subtitle,
                  foreground="#5a5a5a").pack(anchor="w", pady=(2, 0))
        bar = ttk.Progressbar(body, mode="determinate", maximum=100, length=460)
        bar.pack(fill="x", pady=(14, 6))
        status = ttk.Label(body, text="Подключение к серверу…",
                           foreground="#5a5a5a")
        status.pack(anchor="w")
        _center_window_over(dlg, self.root)
        self._log_op("Скачивание установщика…")

        def on_progress(done: int, total: int | None) -> None:
            def apply() -> None:
                if not dlg.winfo_exists():
                    return
                if total:
                    pct = min(100, int(done * 100 / total))
                    bar.configure(value=pct)
                    status.configure(
                        text=f"Скачано {done / 1048576:.1f} из "
                             f"{total / 1048576:.1f} МБ — {pct}%")
                else:
                    status.configure(text=f"Скачано {done / 1048576:.1f} МБ")
            try:
                self.root.after(0, apply)
            except Exception:
                pass

        def finish(ok: bool) -> None:
            try:
                dlg.destroy()
            except Exception:
                pass
            if not ok or not dest_path.is_file():
                self._log_op("Скачивание установщика не удалось", "error")
                messagebox.showerror(
                    window_title,
                    "Не удалось скачать установщик. Проверьте подключение "
                    "к интернету и попробуйте ещё раз.")
                return
            size_mb = dest_path.stat().st_size / 1048576
            self._log_op(f"Установщик скачан: {dest_path} ({size_mb:.1f} МБ)")
            choice = _centered_message(
                self.root, "question", window_title,
                f"Установщик скачан:\n{dest_path}\n\n"
                f"Размер: {size_mb:.1f} МБ\n\nЧто сделать дальше?",
                [("Открыть папку", "folder"), ("Запустить установку", "run"),
                 ("Закрыть", "close")])
            if choice == "folder":
                self._open_in_explorer(str(dest_path.parent))
            elif choice == "run":
                self._launch_installer(str(dest_path))

        def work() -> None:
            ok = download_file(url, dest_path, timeout=600, progress=on_progress)
            try:
                self.root.after(0, lambda: finish(ok))
            except Exception:
                pass

        threading.Thread(target=work, daemon=True).start()

    def _download_rust_installer(self) -> None:
        """Справка → «Скачать DCTools Rust…»: читает update-rust.json
        в фоне и предлагает скачать установщик Rust-версии."""
        from rust_release import fetch_rust_release

        def work() -> None:
            info = fetch_rust_release()
            try:
                self.root.after(0, lambda: self._ask_rust_installer(info))
            except Exception:
                pass

        self._log_op("Проверка Rust-версии…")
        threading.Thread(target=work, daemon=True).start()

    def _ask_rust_installer(self, info: dict) -> None:
        """Диалог перед скачиванием установщика Rust-версии."""
        version = str(info.get("version") or "").strip()
        notes = str(info.get("notes") or "").strip()
        text = (
            f"Доступна Rust-версия DCTools {version}."
            if version
            else "Доступна Rust-версия DCTools."
        )
        if notes:
            text += f"\n\n{notes}"
        text += (
            "\n\nСкачать установщик в папку «Загрузки»?\n"
            "Python-версия останется установленной — Rust ставится отдельно."
        )
        if not messagebox.askyesno("Скачать DCTools Rust", text):
            return
        downloads = Path.home() / "Downloads"
        if not downloads.is_dir():
            downloads = Path.home()
        dest, _renamed = self._et_unique_path(downloads / "dctools-rust_setup.exe")
        self._download_installer(
            info.get("url") or None,
            default_name=dest.name,
            window_title="Скачать DCTools Rust",
            subtitle=f"Версия {version}" if version else "Rust-версия",
            initial_dir=str(downloads),
            destination=dest,
        )

    def _open_in_explorer(self, path: str) -> None:
        """Открывает папку в Проводнике."""
        try:
            import subprocess
            if getattr(os, "startfile", None):
                os.startfile(path)  # type: ignore[attr-defined]
            else:
                subprocess.Popen(["explorer", path])
        except Exception:
            pass

    def _launch_installer(self, path: str) -> None:
        """Запускает установщик (если файл на месте)."""
        try:
            import subprocess
            if not os.path.isfile(path):
                return
            if getattr(os, "startfile", None):
                os.startfile(path)  # type: ignore[attr-defined]
            else:
                subprocess.Popen([path])
        except Exception:
            pass

    def _check_updates_manual(self) -> None:
        """Пункт меню: проверить наличие новой версии и, если есть, обновить."""
        self._run_update_check(manual=True)

    def _check_updates_automatic(self) -> None:
        """Автопроверка обновлений при старте (тихая, без всплывающих окон)."""
        self._run_update_check(manual=False)

    def _run_update_check(self, manual: bool) -> None:
        """Выполняет проверку обновлений в фоновом потоке.

        Результат доставляется в главный поток через self.events (очередь,
        разбирается в _drain_events) — прямой self.root.after из фонового
        потока не потокобезопасен в Tkinter и мог «зависать» диалог."""
        def work() -> None:
            result = check_for_update()
            try:
                self.events.put(("update_check_result", (manual, result)))
            except Exception:
                pass

        threading.Thread(target=work, daemon=True).start()

    def _ask_update(self, update: dict) -> None:
        """Спрашивает, обновлять ли сейчас: «Обновить сейчас» или «Позже».
        При согласии файл скачивается в фоне, программа не закрывается."""
        version = update.get("version", "?")
        notes = (update.get("notes") or "").strip()
        text = f"Доступна новая версия v{version} (у вас v{APP_VERSION})."
        if notes:
            text += f"\n\nЧто нового:\n{notes}"
        text += ("\n\nОбновить сейчас? Файл скачается в фоне, программа продолжит "
                 "работать. Установка — после перезапуска.")
        choice = _centered_message(
            self.root, "question", "Обновление", text,
            [("Обновить сейчас", "now"), ("Позже", "later")])
        if choice != "now":
            return
        self._start_update_download(version, notes, update.get("url", ""))

    def _start_update_download(self, version: str, notes: str, url: str) -> None:
        """Скачивает обновление в фоне со шкалой прогресса. Программа остаётся
        открытой; после загрузки спрашивает, перезапустить ли её сейчас."""
        import tempfile
        from updater import download_file
        dest_dir = Path(tempfile.gettempdir()) / "dctools_update"
        try:
            dest_dir.mkdir(parents=True, exist_ok=True)
        except Exception:
            pass
        dest = dest_dir / f"DCTools_{version}.exe"

        dlg = tk.Toplevel(self.root)
        self._add_dialog_logo(dlg)
        dlg.title("Обновление")
        dlg.transient(self.root)
        dlg.resizable(False, False)
        dlg.protocol("WM_DELETE_WINDOW", lambda: None)
        body = ttk.Frame(dlg, padding=18)
        body.pack(fill="both", expand=True)
        ttk.Label(body, text=f"Скачивается версия v{version}",
                  font=("Segoe UI", 11, "bold")).pack(anchor="w")
        ttk.Label(body, text=f"Текущая версия: v{APP_VERSION}",
                  foreground="#5a5a5a").pack(anchor="w", pady=(2, 0))
        bar = ttk.Progressbar(body, mode="determinate", maximum=100, length=460)
        bar.pack(fill="x", pady=(14, 6))
        status = ttk.Label(body, text="Подключение к серверу…",
                           foreground="#5a5a5a")
        status.pack(anchor="w")
        _center_window_over(dlg, self.root)
        self._global_log(f"Обновление: скачивание v{version}", "info")

        def on_progress(done: int, total: int | None) -> None:
            def apply() -> None:
                if not dlg.winfo_exists():
                    return
                if total:
                    pct = min(100, int(done * 100 / total))
                    bar.configure(value=pct)
                    status.configure(
                        text=f"Скачано {done / 1048576:.1f} из "
                             f"{total / 1048576:.1f} МБ — {pct}%")
                else:
                    status.configure(text=f"Скачано {done / 1048576:.1f} МБ")
            try:
                self.root.after(0, apply)
            except Exception:
                pass

        def finish(ok: bool) -> None:
            try:
                dlg.destroy()
            except Exception:
                pass
            if not ok or not dest.is_file():
                self._global_log("Обновление: не удалось скачать файл", "error")
                messagebox.showerror(
                    "Обновление",
                    "Не удалось скачать обновление. Проверьте подключение "
                    "к интернету и попробуйте ещё раз.")
                return
            self._global_log(f"Обновление v{version}: файл скачан", "ok")
            self._pending_update_path = str(dest)
            self._pending_update_version = version
            self._pending_update_url = url
            choice = _centered_message(
                self.root, "question", "Обновление",
                f"Версия v{version} скачана.\n\n"
                "Перезапустить программу сейчас, чтобы установить обновление?\n"
                "Если выбрать «Позже», обновление установится при следующем "
                "запуске программы.",
                [("Перезапустить", "now"), ("Позже", "later")])
            if choice == "now":
                # страхуемся перед перезапуском: копия конфига и ключа шифрования,
                # чтобы при сбое обновления настройки и токен не потерялись
                self._backup_config_for_update()
                err = run_self_update(str(dest), url)
                if err:
                    self._offer_manual_update(err)
                    return
                self.root.after(100, self._close_for_update)
            else:
                try:
                    self._save_config()
                except Exception:
                    pass
                self._show_toast("Обновление скачано — установится "
                                 "при следующем запуске")

        def work() -> None:
            ok = download_file(url, dest, timeout=300, progress=on_progress)
            try:
                self.root.after(0, lambda: finish(ok))
            except Exception:
                pass

        threading.Thread(target=work, daemon=True).start()

    def _close_for_update(self) -> None:
        try:
            self._save_config()
        except Exception:
            pass
        try:
            self._stop_com_listener()
        except Exception:
            pass
        try:
            self.root.destroy()
        except Exception:
            pass
        # гарантируем выход процесса: helper сможет заменить EXE и сразу
        # запустить новую версию (иначе процесс может задержаться и подмена
        # не произойдёт — именно из-за этого программа «не перезапускалась»)
        os._exit(0)

    def _refresh_uninstall_entry(self) -> None:
        """Обновляет запись программы в «Удаление программ».

        Инсталлятор пишет версию один раз, а автообновление подменяет EXE —
        из-за этого в списке оставалась старая версия и пропадала иконка.
        Правим реестр при каждом запуске (установка пользовательская, права
        администратора не нужны)."""
        if not getattr(sys, "frozen", False):
            return
        try:
            import winreg
        except Exception:
            return
        try:
            exe = Path(sys.executable).resolve()
        except Exception:
            return
        values = {
            "DisplayName": f"DC Tools {APP_VERSION}",
            "DisplayVersion": APP_VERSION,
            "DisplayIcon": f"{exe},0",
            "InstallLocation": str(exe.parent) + "\\",
            "Publisher": "ООО Дельфин центр",
        }
        app_id = "{9F4E2C1A-5B31-4C8E-9A2D-7F3B2C0A6D11}"
        subkeys = [
            rf"Software\Microsoft\Windows\CurrentVersion\Uninstall\{app_id}_is1",
            rf"Software\Microsoft\Windows\CurrentVersion\Uninstall\{app_id}",
        ]
        for root in (winreg.HKEY_CURRENT_USER, winreg.HKEY_LOCAL_MACHINE):
            for sub in subkeys:
                try:
                    with winreg.OpenKey(root, sub, 0, winreg.KEY_SET_VALUE) as key:
                        for name, value in values.items():
                            winreg.SetValueEx(key, name, 0, winreg.REG_SZ, value)
                        try:
                            size_kb = int(exe.stat().st_size / 1024)
                            winreg.SetValueEx(key, "EstimatedSize", 0,
                                              winreg.REG_DWORD, size_kb)
                        except OSError:
                            pass
                        return
                except OSError:
                    continue

    def _open_release_page(self) -> None:
        """Открывает страницу загрузки — запасной путь, если автообновление
        не удалось."""
        try:
            import webbrowser
            from updater import RELEASE_PAGE_URL
            webbrowser.open(RELEASE_PAGE_URL)
        except Exception:
            pass

    def _offer_manual_update(self, err: str) -> None:
        """Сообщает об ошибке автообновления и предлагает скачать вручную."""
        self._update_failed_this_session = True
        self._global_log(f"Обновление не запущено: {err}", "error")
        choice = _centered_message(
            self.root, "error", "Обновление",
            f"{err}\n\nМожно скачать новую версию вручную — "
            "откроется страница загрузки.",
            [("Открыть страницу загрузки", "open"), ("Закрыть", "close")])
        if choice == "open":
            self._open_release_page()

    def _show_update_result(self) -> None:
        """Показывает причину, если обновление не установилось при прошлом
        запуске, и убирает маркер, чтобы сообщение не повторялось."""
        import tempfile
        try:
            path = Path(tempfile.gettempdir()) / "dctools_update_result.txt"
            if not path.is_file():
                return
            text = path.read_text(encoding="utf-8", errors="replace").strip()
            try:
                path.unlink()
            except OSError:
                pass
        except Exception:
            return
        if not text or text == "ok":
            self._global_log("Обновление установлено", "ok")
            return
        self._global_log(f"Обновление не установлено: {text}", "error")
        self._update_failed_this_session = True
        # устаревший файл больше не пригодится — иначе предложение
        # установить обновление появлялось бы снова и снова
        pending = getattr(self, "_pending_update_path", None)
        if pending:
            try:
                Path(pending).unlink()
            except OSError:
                pass
            self._pending_update_path = None
            self._pending_update_version = ""
            self._pending_update_url = ""
            try:
                self._save_config()
            except Exception:
                pass
        choice = _centered_message(
            self.root, "warning", "Обновление не установлено",
            f"Автоматически установить обновление не удалось.\n\n{text}\n\n"
            "Можно скачать новую версию вручную — откроется страница загрузки.",
            [("Открыть страницу загрузки", "open"), ("Закрыть", "close")])
        if choice == "open":
            self._open_release_page()

    def _check_pending_update(self) -> None:
        """При запуске предлагает установить ранее скачанное обновление."""
        path = getattr(self, "_pending_update_path", None)
        if not path:
            return
        try:
            exists = Path(path).is_file()
        except Exception:
            exists = False
        if not exists:
            self._pending_update_path = None
            return
        version = getattr(self, "_pending_update_version", "")
        # скачанное обновление уже установлено (или устарело) — не спрашиваем
        if version and not is_newer(version, APP_VERSION):
            try:
                Path(path).unlink()
            except OSError:
                pass
            self._pending_update_path = None
            self._pending_update_version = ""
            self._pending_update_url = ""
            try:
                self._save_config()
            except Exception:
                pass
            return
        label = f" v{version}" if version else ""
        choice = _centered_message(
            self.root, "question", "Обновление",
            f"Скачано обновление{label}.\n\nУстановить его сейчас?\n"
            "Программа закроется и запустится заново уже новой версией.",
            [("Установить", "now"), ("Позже", "later")])
        if choice != "now":
            return
        err = run_self_update(str(path),
                              getattr(self, "_pending_update_url", "") or "")
        if err:
            self._offer_manual_update(err)
            return
        self.root.after(100, self._close_for_update)

    def _show_toast(self, message: str) -> None:
        """Показывает авто-скрывающийся баннер-уведомление в правом нижнем углу."""
        try:
            toast = tk.Toplevel(self.root)
            toast.overrideredirect(True)
            toast.attributes("-topmost", True)
            # тёмный фон с белым текстом, чтобы было видно на любом экране
            toast.configure(bg="#2C2C2C")
            label = tk.Label(
                toast, text=message, bg="#2C2C2C", fg="#FFFFFF",
                font=("Segoe UI", 10), justify="left",
                padx=14, pady=12,
            )
            label.pack()
            toast.update_idletasks()
            w = toast.winfo_reqwidth()
            h = toast.winfo_reqheight()
            # размещаем в правом нижнем углу экрана
            screen_w = toast.winfo_screenwidth()
            screen_h = toast.winfo_screenheight()
            x = screen_w - w - 20
            y = screen_h - h - 60
            toast.geometry(f"+{x}+{y}")
            # закрываем через 5 секунд
            toast.after(5000, lambda: toast.destroy())
        except Exception:
            pass

    def _enable_copy_menus(self) -> None:
        """Добавляет контекстное меню «Копировать»/«Выбрать всё», Ctrl+C и
        надёжную вставку по Ctrl+V для всех полей ввода (Entry и Text) в окне.

        Вставка по Ctrl+V делегируется штатному событию <<Paste>> — это
        единственный надёжный механизм, работающий и для Entry, и для Text
        (многострочное поле «Код маркировки»). Ручная вставка через
        delete/insert поверх штатной давала двойную вставку и не работала
        в Text."""
        for widget in self._iter_entry_widgets(self.root):
            self._wire_edit_bindings(widget)

    def _iter_entry_widgets(self, widget) -> list:
        """Возвращает все редактируемые виджеты (Entry/Text/ScrolledText)."""
        found: list = []
        for child in widget.winfo_children():
            if isinstance(child, (ttk.Entry, ttk.Spinbox, tk.Entry)):
                found.append(child)
            elif isinstance(child, (tk.Text, scrolledtext.ScrolledText)):
                found.append(child)
            found.extend(self._iter_entry_widgets(child))
        return found

    @staticmethod
    def _paste_into(entry) -> bool:
        """Вставляет текст из буфера обмена в поле. True — если вставка удалась.

        Используем clipboard_get + insert вместо Tcl-команд
        (ttk::entry::Paste / tk_textPaste): этих команд может не быть в
        конкретной сборке Tk, и тогда Ctrl+V молча терялся, потому что событие
        к этому моменту уже перехвачено обработчиком."""
        try:
            text = entry.clipboard_get()
        except Exception:
            return False
        if not text:
            return False
        # readonly/disabled поля нельзя менять — уважаем состояние виджета
        try:
            state = str(entry.cget("state"))
        except Exception:
            state = "normal"
        if state in ("readonly", "disabled"):
            return False
        try:
            if isinstance(entry, (tk.Text, scrolledtext.ScrolledText)):
                try:
                    entry.delete("sel.first", "sel.last")
                except tk.TclError:
                    pass
                entry.insert("insert", text)
            else:
                try:
                    if entry.selection_present():
                        entry.delete("sel.first", "sel.last")
                except tk.TclError:
                    pass
                entry.insert("insert", text)
        except Exception:
            return False
        return True

    @staticmethod
    def _ctrl_key_action(keycode: int, keysym: str) -> str:
        """Определяет действие для Ctrl+<клавиша> независимо от раскладки.

        Возвращает "paste", "copy", "select_all" или "" (нет действия).
        Ориентируемся на физический код клавиши (V=86, C=67, A=65) — он на
        Windows не зависит от раскладки, — и дополнительно на keysym, включая
        кириллические имена (русская раскладка даёт «Cyrillic_em» и т.п.)."""
        ks = (keysym or "").lower()
        if keycode == 86 or ks in ("v", "cyrillic_em"):
            return "paste"
        if keycode == 67 or ks in ("c", "cyrillic_es"):
            return "copy"
        if keycode == 65 or ks in ("a", "cyrillic_ef"):
            return "select_all"
        return ""

    def _wire_edit_bindings(self, entry) -> None:
        """Вешает на конкретный edited-виджет: контекстное меню, Ctrl+C, Ctrl+V.

        Ctrl+V вставляет текст из буфера обмена напрямую; "break" возвращается
        только при успешной вставке, иначе событие уходит нативному механизму
        Tk, чтобы вставка не терялась."""
        menu = tk.Menu(entry, tearoff=0)

        def do_copy():
            try:
                entry.event_generate("<<Copy>>")
            except Exception:
                try:
                    sel = entry.selection_get()
                    entry.clipboard_clear()
                    entry.clipboard_append(sel)
                except Exception:
                    pass

        def do_paste() -> bool:
            """Вставляет текст из буфера обмена в поле. True — если вставка удалась."""
            return self._paste_into(entry)

        def do_select_all():
            if isinstance(entry, (tk.Text, scrolledtext.ScrolledText)):
                try:
                    entry.tag_add("sel", "1.0", "end")
                    entry.mark_set("insert", "end")
                    return "break"
                except Exception:
                    pass
            else:
                try:
                    entry.selection_range(0, "end")
                    entry.icursor("end")
                    return "break"
                except Exception:
                    pass

        menu.add_command(label="Копировать", command=do_copy)
        menu.add_command(label="Вставить", command=do_paste)
        menu.add_command(label="Выбрать всё", command=do_select_all)
        entry.bind("<Button-3>", lambda e, m=menu: m.tk_popup(e.x_root, e.y_root))
        entry.bind("<Control-c>", lambda e: (do_copy(), "break")[1])
        entry.bind("<Control-C>", lambda e: (do_copy(), "break")[1])
        entry.bind("<Control-Insert>", lambda e: (do_copy(), "break")[1])

        def _on_paste_event(_e=None):
            # "break" только если вставка реально удалась; иначе не гасим
            # событие — пусть сработает нативный механизм Tk
            return "break" if do_paste() else None

        entry.bind("<Control-v>", _on_paste_event)
        entry.bind("<Control-V>", _on_paste_event)
        entry.bind("<Shift-Insert>", _on_paste_event)
        entry.bind("<Control-a>", lambda e: do_select_all() or "break")
        entry.bind("<Control-A>", lambda e: do_select_all() or "break")

        # Раскладка меняет keysym (русская: «м» вместо «v»), но физический код
        # клавиши на Windows от раскладки не зависит: V=86, C=67, A=65.
        def _layout_aware(event):
            action = self._ctrl_key_action(
                getattr(event, "keycode", 0),
                str(getattr(event, "keysym", "")),
            )
            if action == "paste":
                return _on_paste_event(event)
            if action == "copy":
                do_copy()
                return "break"
            if action == "select_all":
                return do_select_all() or "break"
            return None

        # add="+" — не перетираем уже навешанные Ctrl+V/C/A на латинице
        entry.bind("<Control-KeyPress>", _layout_aware, add="+")

    def _setup_dnd(self) -> None:
        try:
            self.root.drop_target_register("DND_Files")
            self.root.dnd_bind("<<Drop>>", self._on_drop)
            self.source_entry.drop_target_register("DND_Files")
            self.source_entry.dnd_bind("<<Drop>>", self._on_drop)
            if hasattr(self, "drop_zone"):
                self.drop_zone.drop_target_register("DND_Files")
                self.drop_zone.dnd_bind("<<Drop>>", self._on_drop)
                self.drop_zone.dnd_bind("<<DragEnter>>", self._on_drag_enter)
                self.drop_zone.dnd_bind("<<DragLeave>>", self._on_drag_leave)
            self.drop_enabled = True
        except Exception:
            self.drop_enabled = False

    def _on_drag_enter(self, _event: object) -> None:
        if not self.drop_enabled:
            return
        try:
            self.drop_zone.configure(fg="#2CA847", bg="#eef8ef", relief="solid", bd=2)
        except Exception:
            pass

    def _on_drag_leave(self, _event: object) -> None:
        if not self.drop_enabled:
            return
        try:
            self.drop_zone.configure(fg="#888888", bg="#fafaf9", relief="solid", bd=1)
        except Exception:
            pass

    def _on_drop(self, event: object) -> None:
        if not self.drop_enabled:
            return
        try:
            self.drop_zone.configure(fg="#888888", bg="#fafaf9", relief="solid", bd=1)
        except Exception:
            pass
        raw = getattr(event, "data", None)
        if not raw:
            return
        dropped = [Path(p) for p in _split_drop_paths(str(raw))]
        pdfs = [p for p in dropped if p.suffix.lower() == ".pdf"]
        if not pdfs:
            return
        self._multi_source_files = pdfs
        for p in pdfs:
            self._remember_recent("loaded", str(p))
        if len(pdfs) == 1:
            self.source_var.set(str(pdfs[0]))
            self.combined_output_var.set(str(default_combined_output_path(pdfs[0])))
        else:
            self.source_var.set(
                f"{len(pdfs)} файлов: "
                + "; ".join(str(p) for p in pdfs[:3])
                + (" ..." if len(pdfs) > 3 else "")
            )
            self.combined_output_var.set(
                str(default_combined_output_path(pdfs[0].parent))
            )
        self._update_output_controls()

    def _lock_error_label_height(self, holder: tk.Frame) -> None:
        """Резервирует фиксированную высоту (≈1 строку) рамки подписи ошибки
        даты, чтобы появление/исчезание текста не сдвигало остальную форму,
        но строки формы не раздувались."""
        try:
            import tkinter.font as tkfont
            probe = ttk.Label(holder, text="А", style="Error.TLabel")
            font = probe.cget("font")
            line = tkfont.Font(self.root, font=font).metrics("linespace")
            probe.destroy()
            holder.configure(height=(line or 16) + 4)
            holder.pack_propagate(False)
        except Exception:
            pass

    def _dialog_palette(self) -> dict:
        """Цвета для tk-диалогов под текущую тему."""
        if self.dark_var.get():
            return {"bg": "#1f1f1f", "fg": "#e8e8e8", "field": "#2b2b2b"}
        return {"bg": "#f0f0f0", "fg": "#000000", "field": "#ffffff"}

    def _theme_dialog(self, win: tk.Misc) -> dict:
        """Красит tk-виджеты диалога под текущую тему; возвращает палитру."""
        pal = self._dialog_palette()
        try:
            win.configure(bg=pal["bg"])
        except Exception:
            pass
        self._refresh_tk_colors(win, pal["bg"], pal["fg"], pal["field"])
        # все диалоги программы открываются ровно по центру главного окна
        try:
            top = win.winfo_toplevel()
            if top is not self.root:
                _center_window_over(top, self.root)
        except Exception:
            pass
        return pal

    def _rbtn(self, master, **kwargs) -> "RoundedButton":
        """RoundedButton с применённой текущей темой (для диалогов)."""
        btn = RoundedButton(master, **kwargs)
        try:
            btn.set_theme(bool(self.dark_var.get()),
                          getattr(self, "_current_palette", None))
        except Exception:
            pass
        return btn

    def _logo_photo(self, size: int):
        """Логотип DC Tools нужного размера (из упакованного logo.png), с кэшем."""
        cache = getattr(self, "_logo_cache", {})
        if size in cache:
            return cache[size]
        base_dir = Path(getattr(sys, "_MEIPASS", Path(__file__).resolve().parent))
        source = base_dir / "logo.png"
        if not source.is_file():
            source = base_dir / "centrdelfin.ico"
        if not source.is_file():
            return None
        try:
            from PIL import Image, ImageTk
            img = Image.open(str(source)).convert("RGBA")
            img.thumbnail((size, size), Image.LANCZOS)
            photo = ImageTk.PhotoImage(img)
        except Exception:
            return None
        cache[size] = photo
        self._logo_cache = cache
        return photo

    def _add_dialog_logo(self, win: tk.Misc) -> None:
        """Ставит наш логотип значком окна (в заголовке, слева сверху).

        Вызывается сразу после создания Toplevel: значок появляется в
        системной области заголовка (titlebar), как и у главного окна.
        """
        try:
            base_dir = Path(getattr(sys, "_MEIPASS", Path(__file__).resolve().parent))
            ico = base_dir / "centrdelfin.ico"
            if ico.is_file():
                win.iconbitmap(str(ico))
                return
        except Exception:
            pass
        try:
            photo = self._logo_photo(32)
            if photo is not None:
                win.iconphoto(False, photo)
        except Exception:
            pass

    def _on_manual_theme_change(self) -> None:
        """Ручной выбор темы отключает авто-режим."""
        try:
            if self.auto_theme_var.get():
                self.auto_theme_var.set(False)
                self._stop_auto_theme()
                self._save_config()
        except Exception:
            pass
        self._apply_theme()

    def _on_auto_theme_toggle(self) -> None:
        """Вкл/выкл авто-темы по времени суток."""
        try:
            if self.auto_theme_var.get():
                self._apply_auto_theme_now()
                self._schedule_auto_theme_check()
            else:
                self._stop_auto_theme()
        except Exception:
            pass
        self._save_config()

    def _stop_auto_theme(self) -> None:
        if getattr(self, "_auto_theme_after_id", None):
            try:
                self.root.after_cancel(self._auto_theme_after_id)
            except Exception:
                pass
            self._auto_theme_after_id = None

    def _apply_auto_theme_now(self) -> None:
        """Применяет тему по текущему времени: ночь — тёмная, день — светлая."""
        import datetime as _dt
        try:
            hour = _dt.datetime.now().hour
            night = hour >= 21 or hour < 7
            self.dark_var.set(night)
            self._apply_theme()
        except Exception:
            pass

    def _schedule_auto_theme_check(self) -> None:
        """Проверяет авто-тему раз в 15 минут."""
        self._stop_auto_theme()
        if not self.auto_theme_var.get():
            return
        try:
            self._auto_theme_after_id = self.root.after(15 * 60 * 1000, self._auto_theme_check)
        except Exception:
            self._auto_theme_after_id = None

    def _auto_theme_check(self) -> None:
        if not self.auto_theme_var.get():
            return
        try:
            import datetime as _dt
            hour = _dt.datetime.now().hour
            night = hour >= 21 or hour < 7
            if bool(self.dark_var.get()) != night:
                self.dark_var.set(night)
                self._apply_theme()
            self._schedule_auto_theme_check()
        except Exception:
            self._schedule_auto_theme_check()

    def _apply_theme(self) -> None:
        dark = self.dark_var.get()
        style = ttk.Style(self.root)
        # --- Дизайн-тема: палитра приходит из self.theme_key ---
        if hasattr(self, "_theme_var") and self._theme_var.get() in DESIGN_THEMES:
            self.theme_key = self._theme_var.get()
        pal = _theme(self.theme_key)
        # Sun Valley: контролы рисует sv-ttk, поэтому палитра для остальных
        # элементов (фон root, tk-виджеты) должна совпадать с его фоном.
        if self.theme_key == "sunvalley":
            if sv_ttk is None:
                self.theme_key = DEFAULT_THEME_KEY
                pal = _theme(self.theme_key)
            elif dark:
                pal = dict(pal, bg="#202020", panel="#272727", field="#2d2d2d",
                           fg="#ffffff", muted="#a0a0a0", selected="#3a3a3a")
        bg = pal.get("bg", "#f0f0f0")
        fg = pal.get("fg", "#000000")
        field = pal.get("field", "#ffffff")
        panel = pal.get("panel", "#ffffff")
        sel = pal.get("selected", "#e4e9f0")
        accent = pal.get("accent", "#444444")
        muted = pal.get("muted", "#666666")
        border = "#3a3a3a" if dark else "#c0c0c0"
        radius = pal.get("radius", 6)
        self._current_palette = pal

        # Темы ttkbootstrap: берём из них только палитру, а контролы рисуем
        # проверенным clam-стилем — иначе часть подписей и полей остаётся с
        # фоном предыдущей темы (белые плашки на тёмном фоне).
        tb_only_dark = bool(pal.get("tb") and pal.get("dark"))
        if pal.get("tb"):
            self.dark_var.set(bool(pal.get("dark")))
            dark = bool(pal.get("dark"))
            border = "#3a3a3a" if dark else "#c0c0c0"
        # Тема только с тёмным скином — переключатель «Тёмная тема» неактивен.
        _view = getattr(self, "_view_menu", None)
        if _view is not None:
            try:
                _view.entryconfigure(getattr(self, "_dark_toggle_index", 0),
                                     state="disabled" if tb_only_dark else "normal")
            except Exception:
                pass
        if self.theme_key == "sunvalley" and sv_ttk is not None:
            # Windows 11: кнопки, поля, вкладки и скроллбары — родные sv-ttk;
            # свои стили действий не трогаем (Accent.TButton у sv-ttk уже
            # акцентный), красим только подпись ошибки валидации.
            sv_ttk.set_theme("dark" if dark else "light")
            style.configure(
                "Error.TLabel", background=bg,
                foreground="#f1707b" if dark else "#c42b1c",
            )
        elif dark:
            try:
                style.theme_use("clam")
            except tk.TclError:
                pass
            style.configure(".", background=bg, foreground=fg)
            style.configure("TFrame", background=bg)
            style.configure("TLabelframe", background=bg, foreground=fg)
            style.configure("TLabelframe.Label", background=bg, foreground=fg)
            style.configure("TLabel", background=bg, foreground=fg)
            style.configure(
                "TCheckbutton", background=bg, foreground=fg,
                focuscolor=bg, indicatorrelief="flat", indicatormargin=4,
            )
            style.map(
                "TCheckbutton",
                background=[("active", bg), ("pressed", bg)],
                indicatorcolor=[("selected", accent), ("active", field), ("!selected", field)],
            )
            style.configure(
                "TRadiobutton", background=bg, foreground=fg,
                focuscolor=bg, indicatorrelief="flat", indicatormargin=4,
            )
            style.map(
                "TRadiobutton",
                background=[("active", bg), ("pressed", bg)],
                indicatorcolor=[("selected", accent), ("active", field), ("!selected", field)],
            )
            style.configure(
                "TButton", background=sel, foreground=fg, bordercolor="#000000",
                focuscolor=bg, lightcolor=bg, darkcolor=bg, relief="solid",
                padding=(8, 3),
            )
            style.map("TButton", background=[("active", sel), ("pressed", sel)])
            # акцентная — кнопка главного действия (цвет из палитры)
            style.configure(
                "Accent.TButton", background=accent, foreground="#ffffff",
                bordercolor="#000000", focuscolor=bg, relief="solid",
                lightcolor=accent, darkcolor=accent, padding=(12, 4),
                font=("Segoe UI", 9, "bold"),
            )
            style.map(
                "Accent.TButton",
                background=[("active", accent), ("pressed", accent)],
                foreground=[("active", "#ffffff"), ("pressed", "#ffffff")],
            )
            # серая — действие с дополнительной настройкой (инструменты)
            style.configure(
                "Info.TButton", background=sel, foreground=fg,
                bordercolor="#000000", focuscolor=bg, relief="solid",
                lightcolor=sel, darkcolor=sel, padding=(10, 4),
                font=("Segoe UI", 9, "bold"),
            )
            style.map(
                "Info.TButton",
                background=[("active", sel), ("pressed", sel)],
                foreground=[("active", fg), ("pressed", fg)],
            )
            # серая — предупреждающее действие
            style.configure(
                "Warn.TButton", background=muted, foreground=fg,
                bordercolor="#000000", focuscolor=bg, relief="solid",
                lightcolor=muted, darkcolor=muted, padding=(10, 4),
                font=("Segoe UI", 9, "bold"),
            )
            style.map(
                "Warn.TButton",
                background=[("active", muted), ("pressed", muted)],
                foreground=[("active", fg), ("pressed", fg)],
            )
            # тёмно-серая — отмена / опасное действие / стоп
            style.configure(
                "Danger.TButton", background=sel, foreground=fg,
                bordercolor="#000000", focuscolor=bg, relief="solid",
                lightcolor=sel, darkcolor=sel, padding=(10, 4),
                font=("Segoe UI", 9, "bold"),
            )
            style.map(
                "Danger.TButton",
                background=[("active", sel), ("pressed", sel)],
                foreground=[("active", fg), ("pressed", fg)],
            )
            # нейтральная — второстепенное действие
            style.configure(
                "Neutral.TButton", background=muted, foreground="#ffffff",
                bordercolor="#000000", focuscolor=bg, relief="solid",
                lightcolor=muted, darkcolor=muted, padding=(8, 3),
            )
            style.map(
                "Neutral.TButton",
                background=[("active", muted), ("pressed", muted)],
                foreground=[("active", "#ffffff"), ("pressed", "#ffffff")],
            )
            # подпись ошибки валидации поля
            style.configure("Error.TLabel", background=bg, foreground="#ff8080")
            style.configure(
                "TEntry", fieldbackground=field, foreground=fg,
                bordercolor=border, insertcolor=fg, padding=(4, 3),
            )
            style.map("TEntry", fieldbackground=[("focus", field)], bordercolor=[("focus", accent)])
            style.configure(
                "Treeview", background=field, fieldbackground=field,
                foreground=fg, bordercolor=border,
            )
            style.configure("Treeview.Heading", background=bg, foreground=fg)
            style.map(
                "Treeview",
                background=[("selected", accent)],
                foreground=[("selected", "#ffffff")],
            )
            style.configure("TProgressbar", background=accent, troughcolor=field)
            style.configure("Vertical.TScrollbar", background=sel, troughcolor=bg, arrowcolor=fg, bordercolor=bg)
            style.configure("Horizontal.TScrollbar", background=sel, troughcolor=bg, arrowcolor=fg, bordercolor=bg)
            # вкладки Notebook — читаемые в тёмной теме
            style.configure(
                "TNotebook", background=bg, borderwidth=0, tabmargins=(2, 2, 2, 0),
            )
            style.configure(
                "TNotebook.Tab",
                background=sel, foreground=fg, padding=(14, 4),
                borderwidth=0, focuscolor=bg, bordercolor=border,
            )
            style.map(
                "TNotebook.Tab",
                background=[("selected", accent), ("active", sel)],
                foreground=[("selected", "#ffffff"), ("active", fg)],
                padding=[("selected", (16, 6)), ("active", (14, 4))],
            )
        else:
            # Используем clam и в светлой теме: vista отрисовывает кастомные
            # стили кнопок (Accent/Info/Warn/Neutral) как нативные белые,
            # игнорируя background/foreground → кнопки нечитаемые. В clam
            # цвета работают надёжно в обеих темах.
            try:
                style.theme_use("clam")
            except tk.TclError:
                pass
            style.configure(".", background=bg, foreground=fg)
            style.configure("TFrame", background=bg)
            # ВАЖНО: имена стилей с префиксом T (TLabelframe), иначе тёмные
            # настройки рамок групп из предыдущей темы не сбрасываются.
            style.configure("TLabelframe", background=bg, foreground=fg)
            style.configure("TLabelframe.Label", background=bg, foreground=fg)
            style.configure("TLabel", background=bg, foreground=fg)
            style.configure("TCheckbutton", background=bg, foreground=fg)
            # Сбрасываем «тёмные» карты состояний: стили clam сохраняются при
            # переключении темы, и без явного сброса чекбоксы/радиокнопки
            # остаются чёрными плашками на светлой теме.
            style.map(
                "TCheckbutton",
                background=[("active", bg), ("pressed", bg)],
                indicatorcolor=[("selected", accent), ("active", field), ("!selected", field)],
            )
            style.configure("TRadiobutton", background=bg, foreground=fg)
            style.map(
                "TRadiobutton",
                background=[("active", bg), ("pressed", bg)],
                indicatorcolor=[("selected", accent), ("active", field), ("!selected", field)],
            )
            style.configure(
                "TButton", background=panel, foreground=fg,
                bordercolor="#000000", focuscolor=bg, relief="solid",
                lightcolor=panel, darkcolor=panel, padding=(8, 3),
            )
            style.map("TButton", background=[("active", sel), ("pressed", sel)])
            # TEntry: сбрасываем фон поля и карту фокуса от тёмной темы —
            # иначе после переключения поле при клике становится чёрным.
            style.configure(
                "TEntry", fieldbackground=field, foreground=fg,
                bordercolor=border, insertcolor=fg, padding=(4, 3),
            )
            style.map(
                "TEntry",
                fieldbackground=[("focus", field)],
                bordercolor=[("focus", accent)],
            )
            style.configure(
                "Treeview", background=field, fieldbackground=field,
                foreground=fg, bordercolor=border,
            )
            style.configure("Treeview.Heading", background=bg, foreground=fg)
            style.map(
                "Treeview",
                background=[("selected", accent)],
                foreground=[("selected", "#ffffff")],
            )
            style.configure("TProgressbar", background=accent, troughcolor=field)
            # Скроллбары и фон Notebook тоже возвращаем к светлым цветам
            style.configure(
                "Vertical.TScrollbar", background=sel, troughcolor=bg,
                arrowcolor=fg, bordercolor=bg,
            )
            style.configure(
                "Horizontal.TScrollbar", background=sel, troughcolor=bg,
                arrowcolor=fg, bordercolor=bg,
            )
            style.configure(
                "TNotebook", background=bg, borderwidth=0, tabmargins=(2, 2, 2, 0),
            )
            # акцентная — кнопка главного действия (цвет из палитры)
            style.configure(
                "Accent.TButton", background=accent, foreground="#ffffff",
                bordercolor="#000000", focuscolor=bg, relief="solid",
                lightcolor=accent, darkcolor=accent, padding=(12, 4),
                font=("Segoe UI", 9, "bold"),
            )
            style.map(
                "Accent.TButton",
                background=[("active", accent), ("pressed", accent)],
                foreground=[("active", "#ffffff"), ("pressed", "#ffffff")],
            )
            # серая — действие с дополнительной настройкой (инструменты)
            style.configure(
                "Info.TButton", background=sel, foreground=fg,
                bordercolor="#000000", focuscolor=bg, relief="solid",
                lightcolor=sel, darkcolor=sel, padding=(10, 4),
                font=("Segoe UI", 9, "bold"),
            )
            style.map(
                "Info.TButton",
                background=[("active", sel), ("pressed", sel)],
                foreground=[("active", fg), ("pressed", fg)],
            )
            # серая — предупреждающее действие
            style.configure(
                "Warn.TButton", background=muted, foreground=fg,
                bordercolor="#000000", focuscolor=bg, relief="solid",
                lightcolor=muted, darkcolor=muted, padding=(10, 4),
                font=("Segoe UI", 9, "bold"),
            )
            style.map(
                "Warn.TButton",
                background=[("active", muted), ("pressed", muted)],
                foreground=[("active", fg), ("pressed", fg)],
            )
            # тёмно-серая — отмена / опасное действие / стоп
            style.configure(
                "Danger.TButton", background=sel, foreground=fg,
                bordercolor="#000000", focuscolor=bg, relief="solid",
                lightcolor=sel, darkcolor=sel, padding=(10, 4),
                font=("Segoe UI", 9, "bold"),
            )
            style.map(
                "Danger.TButton",
                background=[("active", sel), ("pressed", sel)],
                foreground=[("active", fg), ("pressed", fg)],
            )
            # нейтральная — второстепенное действие
            style.configure(
                "Neutral.TButton", background=muted, foreground="#ffffff",
                bordercolor=muted, focuscolor=bg, relief="solid",
                lightcolor=muted, darkcolor=muted, padding=(8, 3),
            )
            style.map(
                "Neutral.TButton",
                background=[("active", muted), ("pressed", muted)],
                foreground=[("active", "#ffffff"), ("pressed", "#ffffff")],
            )
            # подпись ошибки валидации поля
            style.configure("Error.TLabel", background=bg, foreground="#c0392b")
            # вкладки — активная крупнее остальных
            style.configure(
                "TNotebook.Tab",
                background=sel, foreground=fg, padding=(14, 4),
                borderwidth=1, focuscolor=bg, bordercolor=border,
            )
            style.map(
                "TNotebook.Tab",
                background=[("selected", panel), ("active", sel)],
                foreground=[("selected", fg), ("active", fg)],
                padding=[("selected", (16, 6)), ("active", (14, 4))],
                bordercolor=[("selected", accent)],
            )

        self.root.configure(bg=bg)
        for _holder in getattr(self, "_error_holders", []):
            try:
                _holder.configure(bg=field)
            except Exception:
                pass
        if self.outer is not None:
            self.outer.configure(style="TFrame")
        if hasattr(self, "global_log"):
            try:
                self.global_log.configure(bg=field, fg=fg, insertbackground=fg)
            except Exception:
                pass
        if hasattr(self, "quick_code_text"):
            try:
                self.quick_code_text.configure(bg=field, fg=fg, insertbackground=fg)
            except Exception:
                pass
        if hasattr(self, "quick_preview_canvas"):
            try:
                self.quick_preview_canvas.configure(bg=field)
            except Exception:
                pass
        if hasattr(self, "dm_full_preview_canvas"):
            try:
                self.dm_full_preview_canvas.configure(bg=field)
            except Exception:
                pass
        if hasattr(self, "drop_zone"):
            try:
                self.drop_zone.configure(bg=field, fg=fg)
            except Exception:
                pass
        if hasattr(self, "_header_title"):
            try:
                self._header_title.configure(bg=bg, fg=fg)
            except Exception:
                pass
        if hasattr(self, "_header_subtitle"):
            try:
                self._header_subtitle.configure(bg=bg, fg=muted)
            except Exception:
                pass
        if hasattr(self, "_header_logo"):
            try:
                self._header_logo.configure(bg=bg)
            except Exception:
                pass

        for widget in self.root.winfo_children():
            self._refresh_style(widget)
        # Дополнительно приводим «сырые» tk-виджеты (Canvas/Frame/Label/Text)
        # к текущей теме — иначе после переключения темы туда-обратно остаются
        # блоки от прошлой темы (например, тёмный превью-канвас на светлой теме).
        self._refresh_tk_colors(self.root, bg, fg, field)
        # Обновляем все закруглённые кнопки под текущую тему (цвет и радиус)
        for widget in self.root.winfo_children():
            self._refresh_rounded(self.root, dark)
        # Навигационные кнопки отмечаем активную страницу
        self._refresh_nav_active()
        # Декоративные эффекты темы: градиентная шапка для grad-тем
        self._apply_background_effect()

    def _apply_background_effect(self) -> None:
        """Рисует декоративные эффекты темы.

        grad-темы (Liquid Glass, Glassmorphism) получают полноэкранный
        градиентный фон под всей рабочей областью; остальные — чистый цвет
        фона из палитры. Честное ограничение Tk: живое размытие под панелями
        невозможно, поэтому «стекло» имитируется светлыми панелями поверх
        градиента.
        """
        pal = _theme(self.theme_key)
        grad = pal.get("grad") or []
        # Удаляем старый градиентный канвас, если был
        for attr in ("_bg_grad_canvas", "_header_top_canvas"):
            old = getattr(self, attr, None)
            if old is not None:
                try:
                    old.destroy()
                except Exception:
                    pass
                setattr(self, attr, None)
        if not grad or len(grad) < 2:
            return
        try:
            w = max(self.root.winfo_width(), 800)
            h = max(self.root.winfo_height(), 600)
            c = tk.Canvas(self.root, width=w, height=h,
                          highlightthickness=0, bd=0)
            c.place(x=0, y=0, relwidth=1.0, relheight=1.0)
            self._bg_grad_canvas = c
            # Канвас опускаем под виджеты: lower() у Canvas требует tag,
            # поэтому переставляем его среди детей root первым элементом.
            try:
                children = self.root.winfo_children()
                if children and children[0] is not c:
                    c.tk.call("lower", str(c))  # в списке детей root канвас станет первым
            except Exception:
                pass
            # Рисуем сразу (синхронно) — after_idle ненадёжен при частом
            # переключении тем и в смоук-рендерах.
            self._redraw_gradient(c, grad, w, h)
        except Exception:
            pass

    def _redraw_gradient(self, canvas: tk.Canvas, colors: list[str],
                         w: int | None = None, h: int | None = None) -> None:
        """Рисует вертикальный градиент на весь канвас."""
        try:
            w = w or max(canvas.winfo_width(), 400)
            h = h or max(canvas.winfo_height(), 400)
            canvas.delete("all")
            from PIL import Image, ImageDraw, ImageTk
            scale = 2
            ww, hh = w * scale, h * scale
            img = Image.new("RGB", (ww, hh), colors[0])
            d = ImageDraw.Draw(img)
            n = max(len(colors) - 1, 1)
            for i in range(n):
                d.rectangle([0, int(hh * i / n), ww, int(hh * (i + 1) / n)],
                            fill=colors[i])
            img = img.resize((w, h), Image.LANCZOS)
            self._gradient_photo = ImageTk.PhotoImage(img)
            canvas.create_image(0, 0, anchor="nw", image=self._gradient_photo)
        except Exception:
            pass

    def _refresh_rounded(self, widget, dark: bool) -> None:
        """Обновляет все RoundedButton под текущую тему (цвет + радиус)."""
        try:
            if isinstance(widget, RoundedButton):
                pal = _theme(self.theme_key)
                widget.radius = int(pal.get("radius", widget.radius))
                widget.set_theme(dark, pal)
        except Exception:
            pass
        for child in widget.winfo_children():
            self._refresh_rounded(child, dark)

    def _refresh_tk_colors(self, widget, bg: str, fg: str, field: str) -> None:
        """Рекурсивно обновляет фон/текст у не-ttk виджетов под текущую тему.

        У tk.Canvas/tk.Text/ttk.Entry-полей — светлый/тёмный фон поля (field),
        у tk.Label/tk.Frame — фоновый bg. Пропускает ttk-виджеты (ими управляет
        стиль) и виджеты со «служебными» цветами внутри диалогов.
        """
        try:
            cls = widget.winfo_class()
            # Не перекрашиваем канвас внутри закруглённой кнопки — им управляет
            # RoundedButton.set_theme()
            if cls == "Canvas" and isinstance(widget.master, RoundedButton):
                return
            if cls in ("Canvas", "Text", "Listbox"):
                try:
                    widget.configure(bg=field)
                    if cls in ("Text", "Listbox"):
                        widget.configure(fg=fg)
                except tk.TclError:
                    pass
            elif cls in ("Frame", "Label") and not isinstance(widget, ttk.Frame):
                try:
                    widget.configure(bg=bg)
                except tk.TclError:
                    pass
                try:
                    if cls == "Label":
                        widget.configure(fg=fg)
                except tk.TclError:
                    pass
        except tk.TclError:
            pass
        for child in widget.winfo_children():
            self._refresh_tk_colors(child, bg, fg, field)

    def _refresh_style(self, widget: tk.Misc) -> None:
        try:
            if isinstance(widget, ttk.Label):
                cur = str(widget.cget("style"))
                if cur == "Error.TLabel":
                    widget.configure(style="Error.TLabel")
                else:
                    widget.configure(style="TLabel")
            elif isinstance(widget, ttk.Combobox):
                # Combobox наследует Entry: без этой ветки стиль сбрасывался
                # на TEntry и у списков пропадала стрелка выбора.
                widget.configure(style="TCombobox")
            elif isinstance(widget, ttk.Entry):
                widget.configure(style="TEntry")
            elif isinstance(widget, ttk.Checkbutton):
                widget.configure(style="TCheckbutton")
            elif isinstance(widget, ttk.Radiobutton):
                widget.configure(style="TRadiobutton")
            elif isinstance(widget, ttk.Button):
                if str(widget.cget("style")) not in _CUSTOM_BUTTON_STYLES:
                    widget.configure(style="TButton")
            elif isinstance(widget, ttk.Frame):
                widget.configure(style="TFrame")
        except tk.TclError:
            pass
        for child in widget.winfo_children():
            self._refresh_style(child)

    def _build_header(self, parent: ttk.Frame) -> None:
        """Компактная верхняя панель с логотипом и названием «DC Tools»."""
        header = ttk.Frame(parent, padding=(8, 4))
        self._header_frame = header
        header.grid(row=0, column=0, columnspan=2, sticky="ew")
        header.columnconfigure(1, weight=1)
        self._header_photo = None
        # цвет фона шапки берём из текущей темы, чтобы label не имел пустого bg
        try:
            style = ttk.Style(self.root)
            hdr_bg = style.lookup("TFrame", "background") or "#f0f0f0"
            hdr_fg = style.lookup("TLabel", "foreground") or "#000000"
        except Exception:
            hdr_bg, hdr_fg = "#f0f0f0", "#000000"
        try:
            self._header_photo = self._logo_photo(28)
            if self._header_photo is not None:
                self._header_logo = tk.Label(
                    header, image=self._header_photo, bg=hdr_bg,
                    relief="flat",
                )
                self._header_logo.grid(row=0, column=0, padx=(2, 8))
        except Exception:
            pass
        title_box = ttk.Frame(header)
        title_box.grid(row=0, column=1, sticky="w")
        self._header_title = tk.Label(
            title_box, text="DC Tools", font=("Segoe UI", 13, "bold"),
            bg=hdr_bg, fg=hdr_fg, anchor="w",
        )
        self._header_title.pack(anchor="w")
        # Подпись под названием: что это за программа и для чего она.
        self._header_subtitle = tk.Label(
            title_box,
            text=("PDF → CSV, этикетки DataMatrix с кодами «Честного знака», "
                  "печать, сканер и журнал операций"),
            font=("Segoe UI", 8),
            bg=hdr_bg, fg=_theme(self.theme_key).get("muted", hdr_fg), anchor="w",
        )
        self._header_subtitle.pack(anchor="w")

    def _build_nav(self, parent: ttk.Frame) -> None:
        """Левая навигация: вертикальный рельс со значками страниц."""
        self._nav_frame = ttk.Frame(parent, padding=(0, 6))
        self._nav_frame.grid(row=1, column=0, sticky="ns", padx=(0, 10))
        self._nav_buttons: dict[str, RoundedButton] = {}
        for name in ("Этикетки DataMatrix", "Быстрый DataMatrix",
                     "Сканер", "PDF → CSV", "Конвертер", "Этикетка", "Журнал"):
            btn = RoundedButton(
                self._nav_frame, text=name,
                command=lambda n=name: self._select_tab(n),
                style="Neutral", padding=(12, 6), icon=NAV_ICONS.get(name),
                align="left",
            )
            btn.pack(side="top", fill="x", pady=(0, 6))
            self._nav_buttons[name] = btn






    def _refresh_nav_active(self) -> None:
        """Подсвечивает активную страницу в навигации палитрой темы."""
        current = getattr(self, "_current_page", None)
        dark = self.dark_var.get()
        pal = _theme(self.theme_key)
        active_bg = pal.get("selected", "#e4e9f0")
        normal_bg = "#2d2d2d" if dark else pal.get("panel", "#ffffff")
        fg = "#ffffff" if dark else pal.get("fg", "#1a1a1a")
        bg_outer = pal.get("bg", "#f0f0f0")
        for name, btn in getattr(self, "_nav_buttons", {}).items():
            try:
                if not btn.winfo_exists():
                    continue
                base = active_bg if name == current else normal_bg
                cfg = btn._cfg
                if (getattr(btn, "_theme_dark", None) == dark
                        and cfg.get("base") == base and cfg.get("fg") == fg):
                    continue  # состояние не изменилось — перерисовка не нужна
                btn._theme_dark = dark
                btn._bg_outer = bg_outer
                cfg["base"] = base
                cfg["active"] = pal.get("field", "#ffffff")
                cfg["fg"] = fg
                btn.canvas.configure(bg=bg_outer)
                btn._redraw()
            except Exception:
                pass

    def _build_ui(self) -> None:
        root_container = ttk.Frame(self.root, padding=8)
        root_container.grid(row=0, column=0, sticky="nsew")
        self.root.columnconfigure(0, weight=1)
        self.root.rowconfigure(0, weight=1)
        # Колонка 0 — рельс навигации, колонка 1 — рабочая область страниц.
        root_container.columnconfigure(1, weight=1)
        root_container.rowconfigure(1, weight=1)

        # Верхняя панель с заголовком и логотипом
        self._build_header(root_container)
        self.dark_check = None
        self._build_nav(root_container)

        # Страницы внутри контейнера справа от рельса: показывается одна.
        self.page_container = ttk.Frame(root_container)
        self.page_container.grid(row=1, column=1, sticky="nsew")
        root_container.rowconfigure(1, weight=1)
        self.pages: dict[str, ttk.Frame] = {}

        # --- Страница 1: PDF -> CSV ---
        tab1 = ttk.Frame(self.page_container, padding=10)
        self.pages["PDF → CSV"] = tab1
        tab1.grid(row=0, column=0, sticky="nsew")

        outer = ttk.Frame(tab1)
        self.outer = outer
        outer.grid(row=0, column=0, sticky="nsew")
        outer.columnconfigure(1, weight=1)

        # Drop zone banner
        drop_outer = ttk.Frame(outer, style="TFrame")
        drop_outer.grid(row=0, column=0, columnspan=3, sticky="ew", pady=(0, 12))
        self.drop_zone = tk.Label(
            drop_outer,
            text="⬇  Перетащите PDF-файлы сюда  ⬇\nили нажмите «Выбрать PDF» ниже",
            font=("Segoe UI", 13, "bold"),
            justify="center",
            fg="#888888",
            bg="#fafaf9",
            relief="solid",
            bd=1,
            height=3,
            padx=20,
            pady=14,
            cursor="hand2",
        )
        self.drop_zone.pack(fill="x")

        ttk.Label(outer, text="Источник:").grid(
            row=1, column=0, sticky="e", padx=(0, 8), pady=(0, 8)
        )
        self.source_entry = ttk.Entry(outer, textvariable=self.source_var)
        self.source_entry.grid(row=1, column=1, sticky="ew", pady=(0, 8))

        source_buttons = ttk.Frame(outer)
        source_buttons.grid(row=1, column=2, padx=(8, 0), pady=(0, 8))
        self.select_file_button = RoundedButton(
            source_buttons, text="Выбрать PDF", command=self._select_pdf,
            style="Neutral", padding=(10, 5),
            icon=ACTION_ICONS["select_pdf"])
        self.select_file_button.grid(row=0, column=0, padx=(0, 6))
        self.select_folder_button = RoundedButton(
            source_buttons, text="Выбрать папку", command=self._select_source_folder,
            style="Neutral", padding=(10, 5),
            icon=ACTION_ICONS["select_folder"])
        self.select_folder_button.grid(row=0, column=1)

        self.merge_csv_check = ttk.Checkbutton(
            outer,
            text="Объединять в один CSV файл",
            variable=self.merge_csv_var,
            command=self._update_output_controls,
        )
        self.merge_csv_check.grid(
            row=2, column=1, columnspan=2, sticky="w", pady=(0, 8)
        )

        ttk.Label(outer, text="Общий CSV:").grid(
            row=3, column=0, sticky="e", padx=(0, 8), pady=(0, 8)
        )
        self.output_entry = ttk.Entry(outer, textvariable=self.combined_output_var)
        self.output_entry.grid(row=3, column=1, sticky="ew", pady=(0, 8))
        self.select_output_button = RoundedButton(
            outer, text="Выбрать файл", command=self._select_output_file,
            style="Neutral", padding=(10, 5),
            icon=ACTION_ICONS["select_file"])
        self.select_output_button.grid(
            row=3, column=2, sticky="ew", padx=(8, 0), pady=(0, 8)
        )

        escape_group = ttk.LabelFrame(outer, text="Разделитель GS в CSV")
        escape_group.grid(row=4, column=1, columnspan=2, sticky="w", pady=(0, 8))
        self.escape_gs_radio = ttk.Radiobutton(
            escape_group, text="Символ GS (обычный)", value="gs",
            variable=self.escape_mode_var,
        )
        self.escape_gs_radio.grid(row=0, column=0, sticky="w", padx=8, pady=2)
        self.escape_1c_radio = ttk.Radiobutton(
            escape_group, text="Для 1С (GS заменён на \\x1d)", value="1c",
            variable=self.escape_mode_var,
        )
        self.escape_1c_radio.grid(row=1, column=0, sticky="w", padx=8, pady=2)
        self.escape_ozon_radio = ttk.Radiobutton(
            escape_group, text="Для OZON (GS заменён на \\u001d)", value="ozon",
            variable=self.escape_mode_var,
        )
        self.escape_ozon_radio.grid(row=2, column=0, sticky="w", padx=8, pady=2)

        ttk.Label(
            outer,
            text=(
                "Для папки PDF-файлы ищутся рекурсивно. "
                "По умолчанию CSV сохраняются рядом с исходными PDF."
            ),
        ).grid(row=7, column=0, columnspan=3, sticky="w", pady=(0, 10))

        actions = ttk.Frame(outer)
        actions.grid(row=8, column=0, columnspan=3, sticky="ew", pady=(0, 8))
        actions.columnconfigure(2, weight=1)
        self.start_button = RoundedButton(
            actions, text="Начать конвертацию", command=self._start,
            style="Accent", padding=(16, 8),
            icon=ACTION_ICONS["convert"])
        self.start_button.grid(row=0, column=0, padx=(0, 8))
        self.stop_button = RoundedButton(
            actions, text="Остановить", command=self._stop,
            style="Danger", padding=(14, 8),
            icon=ACTION_ICONS["stop"])
        self.stop_button.set_enabled(False)
        self.stop_button.grid(row=0, column=1)
        self.open_folder_button = RoundedButton(
            actions, text="Перейти в папку", command=self._open_output_folder,
            style="Neutral", padding=(12, 6),
            icon=ACTION_ICONS["open_folder"])
        self.open_folder_button.grid(row=0, column=2, sticky="w", padx=(12, 0))
        self.open_codes_button = RoundedButton(
            actions, text="Открыть код", command=self._open_codes_dialog,
            style="Info", padding=(12, 6),
            icon=ACTION_ICONS["open_code"])
        self.open_codes_button.grid(row=0, column=3, sticky="w", padx=(12, 0))
        self.excel_button = RoundedButton(
            actions, text="Выгрузить Excel", command=self._export_excel,
            style="Warn", padding=(12, 6),
            icon=ACTION_ICONS["excel"])
        self.excel_button.grid(row=0, column=4, sticky="w", padx=(12, 0))
        ttk.Label(actions, textvariable=self.status_var).grid(
            row=0, column=5, sticky="e", padx=(12, 0)
        )

        self.progress = ttk.Progressbar(outer, mode="determinate")
        self.progress.grid(row=9, column=0, columnspan=3, sticky="ew", pady=(0, 10))

        # --- Страница 2: этикетки DataMatrix (коды из CSV или PDF) ---
        tab2 = ttk.Frame(self.page_container, padding=10)
        self.pages["Этикетки DataMatrix"] = tab2
        tab2.grid(row=0, column=0, sticky="nsew")
        tab2.columnconfigure(0, weight=1)

        # Внутренняя панель: слева — ввод, справа — предпросмотр
        tab2_body = ttk.Frame(tab2)
        tab2_body.grid(row=0, column=0, sticky="nsew")
        tab2.rowconfigure(0, weight=1)
        tab2_body.columnconfigure(0, weight=1)
        tab2_body.columnconfigure(1, weight=0)

        # ===== Левая часть: настройки =====
        # Единая сетка формы: колонка 0 — подписи (прижаты к правому краю,
        # чтобы все поля начинались на одной вертикальной линии), колонка 1 —
        # поля ввода, колонки 2-4 — вспомогательные элементы. Доп. элементы у
        # полей (формат даты, «Жирн.», размер шрифта) собраны в компактный
        # под-фрейм прямо у поля, чтобы ничего не «вываливалось» в дальние колонки.
        left = ttk.Frame(tab2_body, padding=(0, 0, 12, 0))
        left.grid(row=0, column=0, sticky="nsew")
        left.columnconfigure(0, weight=1)
        # правая колонка (превью) получает остаток; левая форма не должна
        # раздуваться на весь экран — ей хватает ~560px
        tab2_body.columnconfigure(0, weight=0, minsize=520)
        tab2_body.columnconfigure(1, weight=1, minsize=280)

        # ===== Блок 1: Данные этикетки =====
        # Единая сетка формы внутри рамки: колонка 0 — подписи (прижаты к правому
        # краю, чтобы все поля начинались на одной вертикальной линии), колонка 1 —
        # поля ввода, колонки 2-4 — вспомогательные элементы. Доп. элементы у
        # полей (формат даты, «Жирн.», размер шрифта) собраны в компактный
        # под-фрейм прямо у поля, чтобы ничего не «вываливалось» в дальние колонки.
        data_frame = ttk.LabelFrame(left, text="Данные этикетки", padding=(10, 6))
        data_frame.grid(row=0, column=0, sticky="ew", pady=(0, 10))
        data_frame.columnconfigure(0, weight=0)
        data_frame.columnconfigure(1, weight=0)
        for _c in (2, 3, 4):
            data_frame.columnconfigure(_c, weight=0)
        # поля ввода не должны растягиваться на всё окно: иначе справа от них
        # большая пустота, а превью ужимается. Дата/срок/партия уже ограничены
        # шириной 15-24, файловые поля — умеренной шириной ниже.

        # --- Строка: файл CSV ---
        ttk.Label(data_frame, text="Файл CSV или PDF\n(по одному коду\nв строке):").grid(
            row=0, column=0, sticky="e", padx=(0, 8), pady=(0, 8)
        )
        self.dm_csv_entry = ttk.Entry(data_frame, textvariable=self.dm_csv_var, width=38)
        self.dm_csv_entry.grid(row=0, column=1, sticky="ew", pady=(0, 8))
        self.dm_pick_files_btn = RoundedButton(
            data_frame, text="Выбрать файлы", command=self._select_dm_csv,
            style="Neutral", padding=(10, 5),
            icon=ACTION_ICONS["select_file"])
        self.dm_pick_files_btn.grid(row=0, column=2, padx=(8, 0), pady=(0, 8))
        self.dm_pick_folder_btn = RoundedButton(
            data_frame, text="Выбрать папку", command=self._select_dm_folder,
            style="Neutral", padding=(10, 5),
            icon=ACTION_ICONS["select_folder"])
        self.dm_pick_folder_btn.grid(row=0, column=3, padx=(8, 0), pady=(0, 8))

        # --- Строка: группа товара ---
        ttk.Label(data_frame, text="Группа товара:").grid(
            row=1, column=0, sticky="e", padx=(0, 8), pady=(0, 8)
        )
        groups = [
            "— без группы —", "Медизделия", "Духи/парфюмерия", "Косметика",
            "Лёгкая промышленность", "Антисептики",
        ]
        self.dm_group_combo = ttk.Combobox(
            data_frame, textvariable=self.dm_group_var, values=groups,
            state="readonly", width=16,
        )
        self.dm_group_combo.grid(row=1, column=1, sticky="w", pady=(0, 8))
        self.dm_group_combo.bind("<<ComboboxSelected>>", self._on_dm_group_change)

        # --- Строка: размер этикетки ---
        ttk.Label(data_frame, text="Размер этикетки (мм):").grid(
            row=2, column=0, sticky="e", padx=(0, 8), pady=(0, 8)
        )
        size_row = ttk.Frame(data_frame)
        size_row.grid(row=2, column=1, sticky="w", pady=(0, 8))
        self.dm_size_combo = ttk.Combobox(
            size_row, textvariable=self.dm_label_size_var,
            values=self._sizes_for_group(self.dm_group_var.get()),
            state="readonly", width=10,
        )
        self.dm_size_combo.pack(side="left")
        self.dm_size_combo.bind("<<ComboboxSelected>>", self._on_preview_input_change)

        # --- Расположение DataMatrix на этикетке (для неквадратных) ---
        ttk.Label(size_row, text="Код на этикетке:").pack(side="left", padx=(12, 4))
        self.dm_code_pos_combo = ttk.Combobox(
            size_row, textvariable=self.dm_code_pos_var,
            values=("По центру", "Слева", "Справа"),
            state="readonly", width=11,
        )
        self.dm_code_pos_combo.pack(side="left")
        self.dm_code_pos_combo.bind("<<ComboboxSelected>>", self._on_preview_input_change)

        # --- Строка: дата производства (поле + формат + «Жирн.» + размер) ---
        ttk.Label(data_frame, text="Дата произв.:").grid(
            row=3, column=0, sticky="ne", padx=(0, 8), pady=(0, 8)
        )
        date_row = ttk.Frame(data_frame)
        date_row.grid(row=3, column=1, sticky="w", pady=(0, 8))
        date_line = ttk.Frame(date_row)
        date_line.pack(anchor="w")
        self.dm_date_entry = ttk.Entry(date_line, textvariable=self.dm_date_var, width=15)
        self.dm_date_entry.pack(side="left")
        self.dm_date_entry.bind("<KeyRelease>", self._on_date_format)
        self.dm_date_fmt_combo = ttk.Combobox(
            date_line, textvariable=self.dm_date_format_var,
            values=self.DATE_FORMATS, state="readonly", width=12,
        )
        self.dm_date_fmt_combo.pack(side="left", padx=(8, 0))
        self.dm_date_fmt_combo.bind("<<ComboboxSelected>>", self._on_date_format)
        self.dm_bold_date_check = ttk.Checkbutton(
            date_line, text="Жирн.", variable=self.dm_bold_date_var, command=self._on_show_change
        )
        self.dm_bold_date_check.pack(side="left", padx=(12, 0))
        self.dm_size_date_spin = self._build_size_stepper(
            date_line, self.dm_size_date_var, self._on_show_change)
        self.dm_size_date_spin.pack(side="left", padx=(8, 0))
        # подпись ошибки — в той же строке справа: не раздувает промежутки
        self.dm_date_error_label = ttk.Label(
            date_line, text="", style="Error.TLabel", anchor="w", wraplength=300,
        )
        self.dm_date_error_label.pack(side="left", padx=(12, 0))
        self.dm_date_tooltip = _make_tooltip(
            self.dm_date_entry,
            "Формат по выбору: ММ.ГГГГ / ММ.ГГ / ДД.ММ.ГГГГ / ДД.ММ.ГГ.\n"
            "Дата производства — не позже сегодня.",
        )

        # --- Строка: срок годности (аналогично дате производства) ---
        ttk.Label(data_frame, text="Годен до:").grid(
            row=4, column=0, sticky="ne", padx=(0, 8), pady=(0, 8)
        )
        expiry_row = ttk.Frame(data_frame)
        expiry_row.grid(row=4, column=1, sticky="w", pady=(0, 8))
        expiry_line = ttk.Frame(expiry_row)
        expiry_line.pack(anchor="w")
        self.dm_expiry_entry = ttk.Entry(
            expiry_line, textvariable=self.dm_expiry_var, width=15
        )
        self.dm_expiry_entry.pack(side="left")
        self.dm_expiry_entry.bind("<KeyRelease>", self._on_date_format)
        self.dm_expiry_fmt_combo = ttk.Combobox(
            expiry_line, textvariable=self.dm_expiry_format_var,
            values=self.DATE_FORMATS, state="readonly", width=12,
        )
        self.dm_expiry_fmt_combo.pack(side="left", padx=(8, 0))
        self.dm_expiry_fmt_combo.bind("<<ComboboxSelected>>", self._on_date_format)
        self.dm_bold_expiry_check = ttk.Checkbutton(
            expiry_line, text="Жирн.", variable=self.dm_bold_expiry_var, command=self._on_show_change
        )
        self.dm_bold_expiry_check.pack(side="left", padx=(12, 0))
        self.dm_size_expiry_spin = self._build_size_stepper(
            expiry_line, self.dm_size_expiry_var, self._on_show_change)
        self.dm_size_expiry_spin.pack(side="left", padx=(8, 0))
        # подпись ошибки — в той же строке справа: не раздувает промежутки
        self.dm_expiry_error_label = ttk.Label(
            expiry_line, text="", style="Error.TLabel", anchor="w", wraplength=300,
        )
        self.dm_expiry_error_label.pack(side="left", padx=(12, 0))
        self.dm_expiry_tooltip = _make_tooltip(
            self.dm_expiry_entry,
            "Формат по выбору: ММ.ГГГГ / ММ.ГГ / ДД.ММ.ГГГГ / ДД.ММ.ГГ.\n"
            "Годен до может быть любым.",
        )

        # --- Строка: партия ---
        ttk.Label(data_frame, text="Партия:").grid(
            row=5, column=0, sticky="e", padx=(0, 8), pady=(0, 8)
        )
        batch_row = ttk.Frame(data_frame)
        batch_row.grid(row=5, column=1, sticky="w", pady=(0, 8))
        self.dm_batch_entry = ttk.Entry(batch_row, textvariable=self.dm_batch_var, width=24)
        self.dm_batch_entry.pack(side="left")
        self.dm_batch_entry.bind("<KeyRelease>", self._on_preview_input_change)
        self.dm_bold_batch_check = ttk.Checkbutton(
            batch_row, text="Жирн.", variable=self.dm_bold_batch_var, command=self._on_show_change
        )
        self.dm_bold_batch_check.pack(side="left", padx=(12, 0))
        self.dm_size_batch_spin = self._build_size_stepper(
            batch_row, self.dm_size_batch_var, self._on_show_change)
        self.dm_size_batch_spin.pack(side="left", padx=(8, 0))

        # --- Строка: наименование ---
        ttk.Label(data_frame, text="Наименование:").grid(
            row=6, column=0, sticky="e", padx=(0, 8), pady=(0, 8)
        )
        name_row = ttk.Frame(data_frame)
        name_row.grid(row=6, column=1, sticky="w", pady=(0, 8))
        self.dm_name_entry = ttk.Entry(name_row, textvariable=self.dm_name_var, width=24)
        self.dm_name_entry.pack(side="left")
        self.dm_name_entry.bind("<KeyRelease>", self._on_preview_input_change)
        self.dm_bold_name_check = ttk.Checkbutton(
            name_row, text="Жирн.", variable=self.dm_bold_name_var, command=self._on_show_change
        )
        self.dm_bold_name_check.pack(side="left", padx=(12, 0))
        self.dm_size_name_spin = self._build_size_stepper(
            name_row, self.dm_size_name_var, self._on_show_change)
        self.dm_size_name_spin.pack(side="left", padx=(8, 0))

        # --- Строка: ручной ввод кода маркировки ---
        ttk.Label(data_frame, text="Код маркировки:").grid(
            row=7, column=0, sticky="e", padx=(0, 8), pady=(0, 8)
        )
        manual_row = ttk.Frame(data_frame)
        manual_row.grid(row=7, column=1, columnspan=3, sticky="ew", pady=(0, 8))
        manual_row.columnconfigure(0, weight=1)
        self.dm_manual_code_var = tk.StringVar()
        self.dm_manual_code_entry = ttk.Entry(
            manual_row, textvariable=self.dm_manual_code_var, width=38
        )
        self.dm_manual_code_entry.grid(row=0, column=0, sticky="ew", padx=(0, 8))
        self.dm_manual_code_entry.bind(
            "<Return>", lambda _e: self._manual_code_generate()
        )
        RoundedButton(
            manual_row, text="Сгенерировать DataMatrix",
            command=self._manual_code_generate, style="Accent",
            padding=(12, 6),
            icon=ACTION_ICONS["dm_generate"]).grid(row=0, column=1)

        # ===== Блок 2: Вывод =====
        output_frame = ttk.LabelFrame(left, text="Вывод", padding=(10, 6))
        output_frame.grid(row=1, column=0, sticky="ew")
        output_frame.columnconfigure(0, weight=0)
        output_frame.columnconfigure(1, weight=1)
        for _c in (2, 3, 4):
            output_frame.columnconfigure(_c, weight=0)

        # --- Строка: сохранить PDF ---
        ttk.Label(output_frame, text="Сохранить PDF:").grid(
            row=0, column=0, sticky="e", padx=(0, 8), pady=(0, 8)
        )
        self.dm_pdf_entry = ttk.Entry(output_frame, textvariable=self.dm_pdf_var, width=38)
        self.dm_pdf_entry.grid(row=0, column=1, sticky="ew", pady=(0, 8))
        RoundedButton(output_frame, text="Выбрать PDF", command=self._select_dm_pdf,
                  style="Neutral", padding=(10, 5),
                      icon=ACTION_ICONS["select_pdf"]).grid(
            row=0, column=2, padx=(8, 0), pady=(0, 8)
        )

        # --- Строка: показывать на этикетке (галочки в 2 аккуратных ряда) ---
        ttk.Label(output_frame, text="Показывать\nна этикетке:").grid(
            row=1, column=0, sticky="e", padx=(0, 8), pady=(0, 8)
        )
        show_opts = ttk.Frame(output_frame)
        show_opts.grid(row=1, column=1, columnspan=4, sticky="w", pady=(0, 8))
        show_opts.columnconfigure(3, weight=1)
        self.dm_show_date_check = ttk.Checkbutton(
            show_opts, text="Дата произв.", variable=self.dm_show_date_var, command=self._on_show_change
        )
        self.dm_show_date_check.grid(row=0, column=0, sticky="w", padx=(0, 16))
        self.dm_show_expiry_check = ttk.Checkbutton(
            show_opts, text="Срок годн.", variable=self.dm_show_expiry_var, command=self._on_show_change
        )
        self.dm_show_expiry_check.grid(row=0, column=1, sticky="w", padx=(0, 16))
        self.dm_show_batch_check = ttk.Checkbutton(
            show_opts, text="Партия", variable=self.dm_show_batch_var, command=self._on_show_change
        )
        self.dm_show_batch_check.grid(row=0, column=2, sticky="w", padx=(0, 16))
        self.dm_show_short_check = ttk.Checkbutton(
            show_opts, text="Укороченный код", variable=self.dm_show_short_var,
            command=self._on_show_change, state="disabled",
        )
        self.dm_show_short_check.grid(row=0, column=3, sticky="w", padx=(0, 0), pady=(0, 0))
        self.dm_show_short_tooltip = _make_tooltip(
            self.dm_show_short_check,
            "Временно отключено: укороченный код (01+GTIN+21 без криптохвоста) "
            "работает некорректно — печатайте полный код.",
        )
        # режим отключён: даже сохранённый конфиг не должен его включать
        self.dm_show_short_var.set(False)
        self.dm_show_code_check = ttk.Checkbutton(
            show_opts, text="Код маркировки", variable=self.dm_show_code_var, command=self._on_show_change
        )
        self.dm_show_code_check.grid(row=1, column=0, sticky="w", pady=(6, 0), padx=(0, 16))
        self.dm_bold_code_check = ttk.Checkbutton(
            show_opts, text="жирн.", variable=self.dm_bold_code_var, command=self._on_show_change
        )
        self.dm_bold_code_check.grid(row=1, column=1, sticky="w", pady=(6, 0), padx=(0, 8))
        self.dm_size_code_spin = self._build_size_stepper(
            show_opts, self.dm_size_code_var, self._on_show_change)
        self.dm_size_code_spin.grid(row=1, column=2, sticky="w", pady=(6, 0))

        # --- Строка: кнопки действий (две аккуратные линейки по 5-6, без
        # пустой колонки с weight=1 — она растягивала форму вправо) ---
        dm_actions = ttk.Frame(output_frame)
        dm_actions.grid(row=2, column=0, columnspan=5, sticky="ew", pady=(4, 8))
        # колонки БЕЗ weight/uniform: иначе все 6 получают ширину самой широкой
        # кнопки и панель раздувается вправо. Кнопки встают по своему тексту.
        self.dm_generate_button = RoundedButton(
            dm_actions, text="Сгенерировать", command=self._generate_dm_pdf,
            style="Accent", padding=(10, 5),
            icon=ACTION_ICONS["dm_generate"])
        self.dm_generate_button.grid(row=0, column=0, padx=(0, 4), pady=2)
        self.dm_generate_tooltip = _make_tooltip(
            self.dm_generate_button, "Создать PDF с этикетками из выбранных CSV или PDF."
        )
        self.dm_preview_button = RoundedButton(
            dm_actions, text="Предпросмотр", command=self._open_full_preview,
            style="Info", padding=(10, 5),
            icon=ACTION_ICONS["dm_preview"])
        self.dm_preview_button.grid(row=0, column=1, padx=(0, 4), pady=2)
        self.dm_print_button = RoundedButton(
            dm_actions, text="Печать", command=self._print_dm_pdf,
            style="Warn", padding=(10, 5),
            icon=ACTION_ICONS["dm_print"])
        self.dm_print_button.grid(row=0, column=2, padx=(0, 4), pady=2)
        self.dm_textlabel_button = RoundedButton(
            dm_actions, text="Этикетка без ДМ", command=self._dm_generate_text_label,
            style="Neutral", padding=(10, 5),
            icon=ACTION_ICONS["dm_plain"])
        self.dm_textlabel_button.grid(row=0, column=3, padx=(0, 4), pady=2)
        self.dm_exportpng_button = RoundedButton(
            dm_actions, text="Экспорт PNG", command=self._export_dm_png,
            style="Warn", padding=(10, 5),
            icon=ACTION_ICONS["png"])
        self.dm_exportpng_button.grid(row=0, column=4, padx=(0, 4), pady=2)
        self.dm_help_button = RoundedButton(
            dm_actions, text="Помощь", command=self._show_dm_help,
            style="Neutral", padding=(10, 5),
            icon=ACTION_ICONS["help"])
        self.dm_help_button.grid(row=1, column=0, padx=(0, 4), pady=2)
        self.dm_textlabel_tooltip = _make_tooltip(
            self.dm_textlabel_button,
            "Создать одну этикетку только из текстовых полей (дата производства, "
            "срок годности, партия, наименование) без DataMatrix."
        )
        self.dm_openpdf_button = RoundedButton(
            dm_actions, text="Открыть PDF", command=self._open_dm_pdf,
            style="Neutral", padding=(10, 5),
            icon=ACTION_ICONS["open_pdf"])
        self.dm_openpdf_button.grid(row=1, column=1, padx=(0, 4), pady=2)
        self.dm_openfolder_button = RoundedButton(
            dm_actions, text="Открыть папку", command=self._open_dm_output_folder,
            style="Neutral", padding=(10, 5),
            icon=ACTION_ICONS["open_folder"])
        self.dm_openfolder_button.grid(row=1, column=2, padx=(0, 4), pady=2)
        self.dm_checkcodes_button = RoundedButton(
            dm_actions, text="Проверка", command=self._check_dm_codes,
            style="Info", padding=(10, 5),
            icon=ACTION_ICONS["dm_check"])
        self.dm_checkcodes_button.grid(row=1, column=3, padx=(0, 4), pady=2)
        self.dm_batchreport_button = RoundedButton(
            dm_actions, text="Отчёт", command=self._export_batch_report,
            style="Neutral", padding=(10, 5),
            icon=ACTION_ICONS["dm_report"])
        self.dm_batchreport_button.grid(row=1, column=4, padx=(0, 4), pady=2)
        self.dm_clear_button = RoundedButton(
            dm_actions, text="Сброс", command=self._clear_input_fields,
            style="Neutral", padding=(10, 5),
            icon=ACTION_ICONS["dm_clear"])
        self.dm_clear_button.grid(row=1, column=5, padx=(0, 4), pady=2)

        # короткие подсказки при наведении на каждую кнопку
        self._dm_action_tooltips = []
        for widget, hint in (
            (self.dm_generate_button,
             "Собрать PDF с этикетками из выбранных CSV/PDF: DataMatrix плюс дата, "
             "срок, партия и наименование. Каждый код после генерации проверяется "
             "обратным декодированием."),
            (self.dm_preview_button,
             "Показать первые 30 этикеток, собранных тем же генератором, что и "
             "печать: видны переносы строк и положение кода."),
            (self.dm_print_button,
             "Построить этикетки во временном PDF и открыть системный диалог "
             "выбора принтера."),
            (self.dm_exportpng_button,
             "Сохранить каждую этикетку отдельным PNG 300 dpi в выбранную папку — "
             "для макетов и типографии."),
            (self.dm_openpdf_button,
             "Открыть последний созданный PDF в системном просмотрщике."),
            (self.dm_openfolder_button,
             "Открыть папку с результатом."),
            (self.dm_checkcodes_button,
             "Проверить структуру кодов: GTIN и контрольная цифра, серия (AI 21), "
             "криптохвост 91/92, дубликаты. Ничего не печатает и не меняет."),
            (self.dm_batchreport_button,
             "Выгрузить Excel-сводку по партии: сколько кодов, уникальных GTIN, "
             "серий и дубликатов."),
        ):
            self._dm_action_tooltips.append(_make_tooltip(widget, hint))

        self.dm_action_row = dm_actions

        # --- Строка: шаблоны этикеток (профили настроек) ---
        profile_row = ttk.Frame(output_frame)
        profile_row.grid(row=3, column=0, columnspan=5, sticky="ew", pady=(0, 8))
        profile_row.columnconfigure(1, weight=1)
        ttk.Label(profile_row, text="Шаблон:").grid(
            row=0, column=0, sticky="e", padx=(0, 8)
        )
        self.dm_profiles_combo = ttk.Combobox(
            profile_row, textvariable=self.dm_profile_name_var,
            state="readonly", width=18,
        )
        self.dm_profiles_combo.grid(row=0, column=1, sticky="ew", padx=(0, 8))
        self.dm_profiles_combo.bind("<<ComboboxSelected>>", self._apply_selected_profile)
        self.dm_save_profile_button = RoundedButton(
            profile_row, text="Сохранить шаблон", command=self._save_profile_dialog,
            style="Info", padding=(10, 5),
            icon=ACTION_ICONS["template_save"])
        self.dm_save_profile_button.grid(row=0, column=2, padx=(0, 6))
        self.dm_load_profile_button = RoundedButton(
            profile_row, text="Загрузить шаблон", command=self._load_profile_dialog,
            style="Neutral", padding=(10, 5),
            icon=ACTION_ICONS["template_load"])
        self.dm_load_profile_button.grid(row=0, column=3)
        self._refresh_profiles_combo()

        # внутренний журнал вкладки убран — всё идёт в общий «Журнал»

        ttk.Label(left, textvariable=self.dm_status_var, anchor="w").grid(
            row=2, column=0, sticky="ew", pady=(8, 0)
        )
        self.dm_progress = ttk.Progressbar(left, mode="determinate", maximum=100)
        self.dm_progress.grid(row=3, column=0, sticky="ew", pady=(4, 0))
        self.dm_progress_label = ttk.Label(left, text="", anchor="w")
        self.dm_progress_label.grid(row=4, column=0, sticky="ew")

        # ===== Правая часть: живой макет одной этикетки =====
        live_frame = ttk.LabelFrame(tab2_body, text="Макет этикетки (пример)")
        live_frame.grid(row=0, column=1, sticky="nsew", padx=(12, 0))
        live_frame.columnconfigure(0, weight=1)
        live_frame.rowconfigure(0, weight=1)

        self.dm_live_canvas = tk.Canvas(
            live_frame, bg="#ffffff", highlightthickness=0, height=340
        )
        self.dm_live_canvas.grid(row=0, column=0, sticky="nsew")

        # при первом построении интерфейса рисуем пустой макет
        self.root.after(100, self._update_live_mock)

        # --- Вкладка 3: Полный предпросмотр убран из вкладок — открывается
        # отдельным модальным окном по кнопке «Предпросмотр» (_open_full_preview).
        # Канвас для него создаётся внутри модального окна.

        # --- Страница 4: Быстрый DataMatrix (одиночный код для проверки) ---
        tab4 = ttk.Frame(self.page_container, padding=10)
        self.pages["Быстрый DataMatrix"] = tab4
        tab4.grid(row=0, column=0, sticky="nsew")
        tab4.columnconfigure(0, weight=1)
        tab4.rowconfigure(3, weight=1)

        ttk.Label(
            tab4,
            text="Вставьте один код маркировки («Честный знак») — программа проверит "
                 "его структуру и покажет DataMatrix 25×25 мм в полном размере "
                 "(читается при наведении телефона).\n"
                 "Поддерживается сканер штрихкодов в клавиатурном режиме: введите "
                 "код в любое поле кода и нажмите Enter — программа перенесёт его "
                 "сюда и запустит проверку.",
        ).grid(row=0, column=0, columnspan=3, sticky="w", pady=(0, 8))

        qrow = ttk.Frame(tab4)
        qrow.grid(row=1, column=0, columnspan=3, sticky="ew", pady=(0, 8))
        qrow.columnconfigure(0, weight=1)
        ttk.Label(qrow, text="Код маркировки:").grid(
            row=0, column=0, sticky="w", pady=(0, 4))
        # многострочное поле — длинный код «Честного знака» не обрезается
        self.quick_code_text = scrolledtext.ScrolledText(
            qrow, height=4, wrap="none", width=70
        )
        self.quick_code_text.grid(row=1, column=0, sticky="ew", padx=(0, 6))
        self.quick_code_text.bind("<KeyRelease>", self._on_quick_code_change)
        self.quick_code_text.bind("<Control-Return>", self._quick_generate)
        RoundedButton(qrow, text="Проверить", command=self._quick_generate,
                   style="Accent", padding=(12, 6),
                       icon=ACTION_ICONS["quick_check"]).grid(
            row=2, column=0, sticky="w", padx=(0, 6), pady=(6, 0))
        # Enter запускает проверку/генерацию — так работают сканеры штрихкодов
        self.quick_code_text.bind("<Return>", self._quick_generate)

        ttk.Label(tab4, textvariable=self.quick_status_var).grid(
            row=2, column=0, columnspan=3, sticky="w", pady=(0, 8))
        self.quick_preview_canvas = tk.Canvas(
            tab4, bg="#ffffff", highlightthickness=0
        )
        self.quick_preview_canvas.grid(row=3, column=0, sticky="nsew")

        # --- Вкладка 7: Сканер (аккумуляция кодов в список + сохранение) ---
        tab7 = ttk.Frame(self.page_container, padding=10)
        self.pages["Сканер"] = tab7
        tab7.grid(row=0, column=0, sticky="nsew")
        tab7.columnconfigure(0, weight=1)
        tab7.rowconfigure(2, weight=1)

        ttk.Label(
            tab7,
            text="Живой приём кодов со сканера. Считанные коды накапливаются в "
                 "списке ниже — их можно очистить или сохранить в CSV.",
            wraplength=620, justify="left",
        ).grid(row=0, column=0, columnspan=4, sticky="w", pady=(0, 6))

        RoundedButton(
            tab7, text="Очистить список", command=self._scanner_clear,
            style="Neutral", padding=(10, 5),
            icon=ACTION_ICONS["scanner_clear"]).grid(row=1, column=0, sticky="w", pady=(0, 6))
        RoundedButton(
            tab7, text="Сохранить в CSV…", command=self._scanner_save_csv,
            style="Accent", padding=(10, 5),
            icon=ACTION_ICONS["csv"]).grid(row=1, column=1, sticky="w", pady=(0, 6), padx=(8, 0))
        RoundedButton(
            tab7, text="Экспорт в Excel…", command=self._scanner_export_xlsx,
            style="Info", padding=(10, 5),
            icon=ACTION_ICONS["excel"]).grid(row=1, column=2, sticky="w", pady=(0, 6), padx=(8, 0))

        self.scanner_log = scrolledtext.ScrolledText(
            tab7, height=12, wrap="none", state="disabled",
            font=("Consolas", 9),
        )
        self.scanner_log.grid(row=2, column=0, columnspan=4, sticky="nsew")
        self.scanner_counter_label = ttk.Label(
            tab7, text="Считано кодов: 0", font=("Arial", 10, "bold"),
        )
        self.scanner_counter_label.grid(row=3, column=0, columnspan=4,
                                        sticky="w", pady=(6, 0))
        # приём сканером уже настроен через меню «Сканер»; сюда коды
        # добавляются в _on_scanner_code.

        # --- Вкладка 6: Конвертер файлов ---
        tab6 = ttk.Frame(self.page_container, padding=12)
        self.pages["Конвертер"] = tab6
        tab6.grid(row=0, column=0, sticky="nsew")
        tab6.columnconfigure(0, weight=1)
        tab6.rowconfigure(1, weight=1)

        # --- Блок: популярные конверсии ---
        pop = ttk.LabelFrame(tab6, text="Популярные конверсии", padding=(10, 6))
        pop.grid(row=0, column=0, sticky="ew", pady=(0, 10))
        pop.columnconfigure(0, weight=1)
        pop_text = (
            "1.  PDF → Word\n"
            "2.  Word → PDF\n"
            "3.  JPG/PNG → PDF\n"
            "4.  PNG ↔ JPG (изображения)\n"
            "5.  HTML → PDF\n"
            "6.  CSV → Excel\n"
            "7.  Excel → CSV\n"
            "8.  TXT → PDF / Word\n"
            "9.  Markdown → HTML / PDF\n"
            "10. PDF → TXT (извлечение текста)"
        )
        ttk.Label(pop, text=pop_text, justify="left").grid(
            row=0, column=0, sticky="w")

        # --- Блок: простой конвертер ---
        conv_frame = ttk.LabelFrame(tab6, text="Конвертация файла", padding=(10, 6))
        conv_frame.grid(row=1, column=0, sticky="nsew")
        conv_frame.columnconfigure(1, weight=1)

        ttk.Label(conv_frame, text="Файл:").grid(
            row=0, column=0, sticky="e", padx=(0, 8), pady=(0, 6))
        self.conv_file_entry = ttk.Entry(conv_frame, textvariable=self.conv_file_var)
        self.conv_file_entry.grid(row=0, column=1, sticky="ew", pady=(0, 6))
        # поддержка перетаскивания файла мышью (drag-and-drop) в поле конвертера
        try:
            self.conv_file_entry.drop_target_register("DND_Files")
            self.conv_file_entry.dnd_bind("<<Drop>>", self._conv_on_drop)
            self.conv_file_entry.configure(validate="key")
        except Exception:
            pass
        RoundedButton(
            conv_frame, text="Выбрать файл", command=self._conv_select_file,
            style="Neutral", padding=(10, 5),
            icon=ACTION_ICONS["select_file"]).grid(row=0, column=2, padx=(8, 0), pady=(0, 6))

        ttk.Label(conv_frame, text="Из формата:").grid(
            row=1, column=0, sticky="e", padx=(0, 8), pady=(0, 6))
        self.conv_from_combo = ttk.Combobox(
            conv_frame, textvariable=self.conv_from_var,
            state="readonly", width=22,
            values=tuple(self.conv_supported.keys()),
        )
        self.conv_from_combo.grid(row=1, column=1, sticky="w", pady=(0, 6))
        self.conv_from_combo.bind("<<ComboboxSelected>>", self._conv_on_from_change)

        ttk.Label(conv_frame, text="В формат:").grid(
            row=2, column=0, sticky="e", padx=(0, 8), pady=(0, 6))
        self.conv_to_combo = ttk.Combobox(
            conv_frame, textvariable=self.conv_to_var,
            state="readonly", width=22,
            values=tuple(self.conv_supported[self.conv_from_var.get()]),
        )
        self.conv_to_combo.grid(row=2, column=1, sticky="w", pady=(0, 6))
        RoundedButton(
            conv_frame, text="Конвертировать", command=self._conv_convert,
            style="Accent", padding=(12, 6),
            icon=ACTION_ICONS["converter"]).grid(row=2, column=2, padx=(8, 0), pady=(0, 6))

        ttk.Label(
            conv_frame,
            text="Выберите исходный формат, целевой формат, файл и нажмите «Конвертировать».\n"
                 "Файл можно перетащить мышью в поле «Файл».\n"
                 "Результат сохраняется рядом с исходным файлом.",
        ).grid(row=3, column=0, columnspan=2, sticky="w", pady=(6, 0))
        RoundedButton(
            conv_frame, text="Открыть папку", command=self._conv_open_folder,
            style="Neutral", padding=(10, 5),
            icon=ACTION_ICONS["open_folder"]).grid(row=3, column=2, padx=(8, 0), pady=(6, 0))

# --- Блок: пакетная конвертация папки (все файлы исходного формата) ---
        ttk.Separator(conv_frame).grid(row=4, column=0, columnspan=3,
                                       sticky="ew", pady=(8, 6))
        self.conv_folder_var = tk.StringVar()
        ttk.Label(conv_frame, text="Папка:").grid(
            row=5, column=0, sticky="e", padx=(0, 8), pady=(0, 6))
        ttk.Entry(conv_frame, textvariable=self.conv_folder_var,
                  state="readonly").grid(
            row=5, column=1, sticky="ew", pady=(0, 6))
        RoundedButton(
            conv_frame, text="Выбрать папку", command=self._conv_select_folder,
            style="Neutral", padding=(10, 5),
            icon=ACTION_ICONS["select_folder"]).grid(row=5, column=2, padx=(8, 0), pady=(0, 6))
        self.conv_folder_status = ttk.Label(
            conv_frame, text="", foreground="#666",
        )
        self.conv_folder_status.grid(row=6, column=0, columnspan=3, sticky="w")
        RoundedButton(
            conv_frame, text="Конвертировать папку",
            command=self._conv_folder_convert, style="Accent", padding=(12, 6),
            icon=ACTION_ICONS["converter"]).grid(row=7, column=1, sticky="w", pady=(6, 0))
        ttk.Label(
            conv_frame,
            text="Все файлы выбранного исходного формата в этой папке будут\n"
                 "конвертированы в целевой формат (результат — рядом с каждым файлом).",
            foreground="#666",
        ).grid(row=8, column=0, columnspan=3, sticky="w", pady=(4, 0))

        # --- Вкладка Этикетка (EAN-13 + дата производства + срок годности) ---
        # Вставляется перед Журналом, который всегда должен оставаться последним.
        et_tab = ttk.Frame(self.page_container, padding=10)
        self.pages["Этикетка"] = et_tab
        et_tab.grid(row=0, column=0, sticky="nsew")
        et_tab.columnconfigure(0, weight=1)
        et_tab.rowconfigure(0, weight=1)

        et_body = ttk.Frame(et_tab)
        et_body.grid(row=0, column=0, sticky="nsew")
        et_tab.rowconfigure(0, weight=1)
        et_body.columnconfigure(0, weight=1)
        et_body.columnconfigure(1, weight=0)

        # Левая часть — поля ввода
        et_left = ttk.Frame(et_body, padding=(0, 0, 12, 0))
        et_left.grid(row=0, column=0, sticky="nsew")
        et_left.columnconfigure(0, weight=1)

        form = ttk.LabelFrame(et_left, text="Данные этикетки", padding=(10, 6))
        form.grid(row=0, column=0, sticky="ew", pady=(0, 10))
        form.columnconfigure(1, weight=1)

        # GTIN (GS1) — необязательный. Поле и подсказка живут в одной ячейке,
        # поэтому длинный текст не сдвигает вёрстку вправо. Надпись прижата
        # к верхней строке (sticky="ne"), а не по центру между полем и подсказкой
        ttk.Label(form, text="GTIN (GS1):").grid(
            row=0, column=0, sticky="ne", padx=(0, 8), pady=(0, 8))
        gtin_cell = ttk.Frame(form)
        gtin_cell.grid(row=0, column=1, columnspan=2, sticky="ew", pady=(0, 8))
        gtin_top = ttk.Frame(gtin_cell)
        gtin_top.pack(fill="x")
        self.et_gtin_entry = ttk.Entry(gtin_top, textvariable=self.et_gtin_var, width=16)
        self.et_gtin_entry.pack(side="left")
        ttk.Checkbutton(
            gtin_top, text="Штрих-код", variable=self.et_show_gtin_var,
        ).pack(side="left", padx=(8, 0))
        # значок подсказки: по наведению открывает окно с правилами GTIN
        self.et_gtin_info = tk.Label(
            gtin_top, text="ⓘ", foreground="#3b6fd4", cursor="hand2",
            font=("Segoe UI", 10),
        )
        self.et_gtin_info.pack(side="left", padx=(6, 0))
        # подсказка СРАЗУ ПОД строкой: ошибка — красным, соответствие — зелёным
        self.et_gtin_hint_var = tk.StringVar(value="")
        self.et_gtin_hint_label = ttk.Label(
            gtin_cell, textvariable=self.et_gtin_hint_var, foreground="#1a7f37",
        )
        self.et_gtin_hint_label.pack(anchor="w", pady=(2, 0))
        # наведение на значок и на саму подсказку показывает модальное окно
        for _w in (self.et_gtin_info, self.et_gtin_hint_label):
            _w.bind("<Enter>", self._et_gtin_help_schedule, add="+")
            _w.bind("<Leave>", self._et_gtin_help_cancel, add="+")

        # Наименование
        ttk.Label(form, text="Наименование:").grid(
            row=1, column=0, sticky="e", padx=(0, 8), pady=(0, 8))
        self.et_name_row = ttk.Frame(form)
        self.et_name_row.grid(row=1, column=1, columnspan=2, sticky="ew", pady=(0, 8))
        self.et_name_entry = ttk.Entry(self.et_name_row, textvariable=self.et_name_var)
        self.et_name_entry.pack(side="left", fill="x", expand=True)
        ttk.Checkbutton(
            self.et_name_row, text="Жирн.", variable=self.et_bold_name_var,
        ).pack(side="left", padx=(12, 0))
        self._et_build_size_stepper(self.et_name_row, self.et_size_name_var).pack(
            side="left", padx=(8, 0))

        # Дата производства + формат + жирн + размер
        ttk.Label(form, text="Дата производства:").grid(
            row=2, column=0, sticky="e", padx=(0, 8), pady=(0, 8))
        self.et_date_row = ttk.Frame(form)
        self.et_date_row.grid(row=2, column=1, columnspan=2, sticky="ew", pady=(0, 8))
        self.et_date_entry = ttk.Entry(self.et_date_row, textvariable=self.et_date_var, width=14)
        self.et_date_entry.pack(side="left")
        self.et_date_format_combo = ttk.Combobox(
            self.et_date_row, textvariable=self.et_date_format_var,
            values=("ДД.ММ.ГГГГ", "ММ.ГГГГ"), state="readonly", width=12)
        self.et_date_format_combo.pack(side="left", padx=(8, 0))
        ttk.Checkbutton(
            self.et_date_row, text="Жирн.", variable=self.et_bold_date_var,
        ).pack(side="left", padx=(12, 0))
        self._et_build_size_stepper(self.et_date_row, self.et_size_date_var).pack(
            side="left", padx=(8, 0))
        # инлайн-подсказка о несуществующей дате
        self.et_date_error_var = tk.StringVar(value="")
        ttk.Label(
            self.et_date_row, textvariable=self.et_date_error_var,
            foreground="#c62828",
        ).pack(side="left", padx=(10, 0))

        # Годен до + формат + жирн + размер
        ttk.Label(form, text="Годен до:").grid(
            row=3, column=0, sticky="e", padx=(0, 8), pady=(0, 8))
        self.et_expiry_row = ttk.Frame(form)
        self.et_expiry_row.grid(row=3, column=1, columnspan=2, sticky="ew", pady=(0, 8))
        self.et_expiry_entry = ttk.Entry(self.et_expiry_row, textvariable=self.et_expiry_var, width=14)
        self.et_expiry_entry.pack(side="left")
        self.et_expiry_format_combo = ttk.Combobox(
            self.et_expiry_row, textvariable=self.et_expiry_format_var,
            values=("ДД.ММ.ГГГГ", "ММ.ГГГГ"), state="readonly", width=12)
        self.et_expiry_format_combo.pack(side="left", padx=(8, 0))
        ttk.Checkbutton(
            self.et_expiry_row, text="Жирн.", variable=self.et_bold_expiry_var,
        ).pack(side="left", padx=(12, 0))
        self._et_build_size_stepper(self.et_expiry_row, self.et_size_expiry_var).pack(
            side="left", padx=(8, 0))
        # инлайн-подсказка о несуществующей дате
        self.et_expiry_error_var = tk.StringVar(value="")
        ttk.Label(
            self.et_expiry_row, textvariable=self.et_expiry_error_var,
            foreground="#c62828",
        ).pack(side="left", padx=(10, 0))

        # Партия + жирн + размер
        ttk.Label(form, text="Партия:").grid(
            row=4, column=0, sticky="e", padx=(0, 8), pady=(0, 8))
        self.et_batch_row = ttk.Frame(form)
        self.et_batch_row.grid(row=4, column=1, columnspan=2, sticky="ew", pady=(0, 8))
        self.et_batch_entry = ttk.Entry(self.et_batch_row, textvariable=self.et_batch_var, width=24)
        self.et_batch_entry.pack(side="left")
        ttk.Checkbutton(
            self.et_batch_row, text="Жирн.", variable=self.et_bold_batch_var,
        ).pack(side="left", padx=(12, 0))
        self._et_build_size_stepper(self.et_batch_row, self.et_size_batch_var).pack(
            side="left", padx=(8, 0))

        # Размер этикетки (пока только 30×20)
        ttk.Label(form, text="Размер этикетки (мм):").grid(
            row=5, column=0, sticky="e", padx=(0, 8), pady=(0, 8))
        # стрелка выпадающего списка рисуется самим ttk.Combobox (тема vista),
        # поэтому никаких накладных кнопок не нужно — выглядит как родная
        self.et_size_combo = ttk.Combobox(
            form, textvariable=self.et_size_var,
            values=("30 × 20", "25 × 25"), state="readonly", width=16)
        self.et_size_combo.grid(row=5, column=1, sticky="w", pady=(0, 8))

        ttk.Label(
            et_left,
            text="GTIN (GS1) — международный номер товара: 8, 12 (UPC-A), 13 (EAN-13)\n"
                 "или 14 цифр. Для печати приводится к 13-значному EAN-13:\n"
                 "GTIN-14 04630196122994 → 4630196122994; GTIN-8 96385074 → 0000096385074.\n"
                 "Дата и срок — ДД.ММ.ГГГГ или ММ.ГГГГ. GTIN необязателен.",
            justify="left",
        ).grid(row=1, column=0, sticky="w", pady=(0, 10))

        # Кнопки
        btn_row = ttk.Frame(et_left)
        btn_row.grid(row=2, column=0, sticky="w")
        self.et_preview_btn = RoundedButton(
            btn_row, text="Открыть в окне", command=self._et_open_preview_window,
            style="Neutral", padding=(12, 6),
                icon=ACTION_ICONS["label_window"])
        self.et_preview_btn.grid(row=0, column=0, padx=(0, 8))
        self.et_print_btn = RoundedButton(
            btn_row, text="Печать", command=self._et_print,
            style="Accent", padding=(12, 6),
                icon=ACTION_ICONS["dm_print"])
        self.et_print_btn.grid(row=0, column=1, padx=(0, 8))
        self.et_save_pdf_btn = RoundedButton(
            btn_row, text="Сохранить PDF", command=self._et_save_pdf,
            style="Info", padding=(12, 6),
                icon=ACTION_ICONS["label_pdf"])
        self.et_save_pdf_btn.grid(row=0, column=2, padx=(0, 8))
        self.et_open_folder_btn = RoundedButton(
            btn_row, text="Открыть папку", command=self._et_open_folder,
            style="Neutral", padding=(12, 6),
                icon=ACTION_ICONS["open_folder"])
        self.et_open_folder_btn.grid(row=0, column=3, padx=(0, 8))
        ttk.Label(
            et_left, textvariable=self.et_status_var, foreground="#555555",
        ).grid(row=3, column=0, sticky="w", pady=(8, 0))

        # Правая часть — предпросмотр
        et_right = ttk.Frame(et_body)
        et_right.grid(row=0, column=1, sticky="nsew", padx=(12, 0))
        ttk.Label(et_right, text="Предпросмотр:").grid(row=0, column=0, sticky="w", pady=(0, 6))
        self.et_preview_canvas = tk.Canvas(
            et_right, bg="#ffffff", highlightthickness=1,
            highlightbackground="#cccccc", width=360, height=320)
        self.et_preview_canvas.grid(row=1, column=0, sticky="nsew")
        # при изменении размера окна заново центрируем изображение этикетки
        self.et_preview_canvas.bind(
            "<Configure>", self._et_recenter_preview)
        # пометка реального размера и масштаба под канвасом
        self.et_scale_var = tk.StringVar(value="")
        scale_row = ttk.Frame(et_right)
        scale_row.grid(row=2, column=0, sticky="w", pady=(4, 0))
        ttk.Checkbutton(
            scale_row, text="1:1 (реальный размер)",
            variable=self.et_zoom_var,
            command=self._schedule_et_preview,
        ).pack(side="left")
        ttk.Label(
            scale_row, textvariable=self.et_scale_var, foreground="#666666",
        ).pack(side="left", padx=(10, 0))

        # --- Живой предпросмотр: перерисовка при изменении любых полей ---
        def _ref(_e=None) -> None:
            self._schedule_et_preview()
        # поля даты/срока обрабатываются форматтером _et_format_date,
        # GTIN — фильтром цифр и проверкой стандарта GS1
        for _w in (self.et_name_entry, self.et_batch_entry):
            _w.bind("<KeyRelease>", _ref)
        self.et_gtin_entry.bind("<KeyRelease>", self._et_gtin_input)
        self.et_date_entry.bind("<KeyRelease>",
                                lambda e: self._et_format_date(self.et_date_entry,
                                                               self.et_date_format_var))
        self.et_expiry_entry.bind("<KeyRelease>",
                                  lambda e: self._et_format_date(self.et_expiry_entry,
                                                                 self.et_expiry_format_var))
        self.et_date_format_combo.bind(
            "<<ComboboxSelected>>",
            lambda e: self._et_format_date(self.et_date_entry, self.et_date_format_var))
        self.et_expiry_format_combo.bind(
            "<<ComboboxSelected>>",
            lambda e: self._et_format_date(self.et_expiry_entry, self.et_expiry_format_var))
        for _v in (self.et_show_gtin_var, self.et_bold_name_var, self.et_bold_date_var,
                   self.et_bold_expiry_var, self.et_bold_batch_var):
            _v.trace_add("write", lambda *a: self._schedule_et_preview())
        # срабатывает и при вставке из буфера, и при программном изменении
        for _tv in (self.et_name_var, self.et_batch_var):
            _tv.trace_add("write", lambda *a: self._schedule_et_preview())
        self.et_gtin_var.trace_add("write", lambda *a: self._et_gtin_input())
        for _s in (self.et_size_name_var, self.et_size_date_var,
                   self.et_size_expiry_var, self.et_size_batch_var):
            _s.trace_add("write", lambda *a: self._schedule_et_preview())
        self.et_size_combo.bind("<<ComboboxSelected>>", _ref)
        # первичная отрисовка
        self.root.after(300, self._schedule_et_preview)

        # --- Вкладка Журнал: всегда добавляется ПОСЛЕДНЕЙ, чтобы она была
        #     самой правой в ленте независимо от количества вкладок. ---
        tab5 = ttk.Frame(self.page_container, padding=10)
        self.pages["Журнал"] = tab5
        tab5.grid(row=0, column=0, sticky="nsew")
        tab5.columnconfigure(0, weight=1)
        tab5.rowconfigure(2, weight=1)

        ttk.Label(
            tab5,
            text="Журнал событий программы: операции, статусы и ошибки со всех вкладок.",
        ).grid(row=0, column=0, sticky="w", pady=(0, 8))

        # --- буфер последних файлов: 10 загруженных и 10 сгенерированных ---
        hist = ttk.Frame(tab5)
        hist.grid(row=1, column=0, sticky="ew", pady=(0, 8))
        hist.columnconfigure(0, weight=1)
        hist.columnconfigure(1, weight=1)

        loaded_box = ttk.LabelFrame(hist, text="Загруженные файлы (последние 10)")
        loaded_box.grid(row=0, column=0, sticky="nsew", padx=(0, 6))
        self.recent_loaded_list = tk.Listbox(loaded_box, height=4,
                                             exportselection=False)
        self.recent_loaded_list.pack(fill="both", expand=True, padx=4, pady=4)
        self.recent_loaded_list.bind(
            "<Double-Button-1>",
            lambda _e: self._open_recent_item(self.recent_loaded_list,
                                              self.recent_loaded))

        gen_box = ttk.LabelFrame(hist, text="Сгенерированные файлы (последние 10)")
        gen_box.grid(row=0, column=1, sticky="nsew", padx=(6, 0))
        self.recent_generated_list = tk.Listbox(gen_box, height=4,
                                                exportselection=False)
        self.recent_generated_list.pack(fill="both", expand=True, padx=4, pady=4)
        self.recent_generated_list.bind(
            "<Double-Button-1>",
            lambda _e: self._open_recent_item(self.recent_generated_list,
                                              self.recent_generated))
        self._refresh_recent_lists()

        self.global_log = scrolledtext.ScrolledText(
            tab5, state="disabled", wrap="word", width=100, height=24
        )
        self.global_log.grid(row=2, column=0, sticky="nsew")
        # цветовые уровни: успех — зелёный, ошибка — красный, прочее — серый
        self.global_log.tag_configure("log_ok", foreground="#1a7f37")
        self.global_log.tag_configure("log_error", foreground="#c62828")
        self.global_log.tag_configure("log_info", foreground="#5a5a5a")
        # двойной клик по строке журнала — расшифровка найденного в ней кода
        self.global_log.bind("<Double-Button-1>", self._on_dm_log_double)

        log_btns = ttk.Frame(tab5)
        log_btns.grid(row=3, column=0, sticky="ew", pady=(8, 0))
        RoundedButton(
            log_btns, text="Очистить журнал",
            command=self._clear_global_log, style="Neutral", padding=(10, 5),
            icon=ACTION_ICONS["journal_clear"]).pack(side="left")
        ttk.Label(
            log_btns, text="Двойной клик по строке — подробности кода (если это код маркировки)."
        ).pack(side="left", padx=12)

        # перетаскивание вкладок мышкой
        self._setup_tab_drag()
        # приём сканера штрихкодов (клавиатурный режим)
        self._setup_scanner()

        # после отрисовки всех элементов подгоняем размер окна под содержимое,
        # чтобы ни нижняя, ни правая граница не обрезали контент
        self.root.after(50, self._fit_window)
        # ошибки/предупреждения со всех вкладок теперь автоматически пишутся
        # в «Журнал» — централизованный перехват messagebox
        _install_centered_dialogs(self.root)
        self._install_messagebox_log_hook()
        # версия и иконка в «Удаление программ» должны совпадать с текущими
        self._refresh_uninstall_entry()
        # показать причину сбоя прошлого обновления, затем предложить
        # установить ранее скачанное обновление
        self.root.after(1200, self._show_update_result)
        self.root.after(1500, self._check_pending_update)

    def _fit_window(self) -> None:
        """Автоматически подстраивает размер окна, чтобы весь контент
        помещался без обрезания по краям."""
        # Если размер/позицию восстановили из конфига, не трогаем окно:
        # пользователь сам выбрал эти размеры. Применяем сохранённую
        # геометрию ещё раз — на момент первого вызова окно могло быть
        # ещё не показано, и Tk не применил размер.
        if getattr(self, "_geometry_restored", False):
            saved = getattr(self, "_saved_geometry", "")
            if saved:
                try:
                    self.root.geometry(saved)
                except Exception:
                    pass
            return
        try:
            self.root.update_idletasks()
            # требуемые размеры по содержимому
            req_w = self.root.winfo_reqwidth()
            req_h = self.root.winfo_reqheight()
            cur_w, cur_h = self.root.winfo_width(), self.root.winfo_height()
            # берём максимум: не меньше требуемого, но не больше в разумных пределах
            new_w = max(cur_w, min(req_w, 2000))
            new_h = max(cur_h, min(req_h, 1200))
            if new_w != cur_w or new_h != cur_h:
                self.root.geometry(f"{new_w}x{new_h}")
        except Exception:
            pass

    def _set_dm_csv_files(self, files: list[Path]) -> None:
        """Сохраняет список CSV/PDF-файлов и обновляет поле выбора и предпросмотр."""
        self._dm_csv_files = list(files)
        self._dm_cached_first_code = None
        if not files:
            return
        # кешируем первый код заранее, чтобы не перечитывать все файлы при каждом
        # обновлении живого макета (это и было причиной сильных тормозов)
        try:
            from converter import parse_csv_codes
            if any(f.suffix.lower() == ".pdf" for f in files):
                # декодирование PDF заметно дольше чтения текста — показываем
                # курсор ожидания, чтобы выбор файла не выглядел зависшим
                self.root.configure(cursor="watch")
                self.root.update_idletasks()
            try:
                text = self._collect_dm_csv_text()
            finally:
                self.root.configure(cursor="")
            codes = parse_csv_codes(text)
            self._dm_cached_first_code = codes[0] if codes else None
        except Exception:
            self._dm_cached_first_code = None
        if len(files) == 1:
            self.dm_csv_var.set(str(files[0]))
            self.dm_pdf_var.set(str(self._dm_default_output(files[0])))
        else:
            self.dm_csv_var.set(
                f"{len(files)} файлов: "
                + "; ".join(str(p) for p in files[:2])
                + (" ..." if len(files) > 2 else "")
            )
            self.dm_pdf_var.set(str(self._dm_default_output(files[0])))
        self._update_live_mock()

    @staticmethod
    def _sanitize_filename_part(value: str, limit: int = 60) -> str:
        """Убирает из части имени файла символы, запрещённые в Windows."""
        cleaned = "".join(" " if char in '<>:"/\\|?*' else char for char in value)
        cleaned = " ".join(cleaned.split())
        return cleaned[:limit].strip()

    def _dm_default_output(self, source: Path) -> Path:
        """Имя итогового PDF: «Наименование 30x20_этикетки.pdf».

        Наименование берётся из поля «Наименование», размер — из выбранного
        размера этикетки. Суффикс «_этикетки» не даёт перезаписать исходный
        заказ, если источником был PDF."""
        try:
            size_w, size_h = self._parse_label_size(self.dm_label_size_var.get())
            size_part = f"{size_w:g}x{size_h:g}"
        except Exception:
            size_part = ""
        base = self._sanitize_filename_part(self.dm_name_var.get().strip()) or source.stem
        parts = [base] + ([size_part] if size_part else [])
        return source.with_name(" ".join(parts) + "_этикетки.pdf")

    def _schedule_preview(self, delay_ms: int = 30) -> None:
        """Отложенный запуск предпросмотра — чтобы канвас успел получить
        размер и не было дёргания рамки при перерисовке."""
        if hasattr(self, "_preview_after_id") and self._preview_after_id:
            try:
                self.root.after_cancel(self._preview_after_id)
            except Exception:
                pass
        self._preview_after_id = self.root.after(delay_ms, self._preview_dm)

    def _schedule_et_preview(self, delay_ms: int = 350) -> None:
        """Отложенная (debounce) перерисовка живого предпросмотра этикетки.

        Вызывается при любом изменении полей вкладки «Этикетка». Игнорирует
        ввод в процессе, чтобы не запускать генерацию zint на каждое нажатие
        клавиши — ждёт небольшой паузы после последнего изменения."""
        if not getattr(self, "_et_preview_enabled", True):
            return
        if hasattr(self, "_et_preview_after_id") and self._et_preview_after_id:
            try:
                self.root.after_cancel(self._et_preview_after_id)
            except Exception:
                pass
        self._et_preview_after_id = self.root.after(delay_ms, lambda: self._et_preview(silent=True))

    def _select_dm_csv(self) -> None:
        selected = filedialog.askopenfilenames(
            title="Выберите файлы с кодами (CSV или PDF)",
            initialdir=self._dialog_initial_dir(),
            filetypes=(
                ("CSV, TXT и PDF", "*.csv *.txt *.pdf"),
                ("CSV files", "*.csv"),
                ("PDF files", "*.pdf"),
                ("All files", "*.*"),
            ),
        )
        if selected:
            self._set_dm_csv_files([Path(p) for p in selected])
            self._remember_dir(str(Path(selected[0]).parent))

    def _dialog_initial_dir(self) -> str:
        """Начальная папка для диалогов выбора файлов: last_dir, затем last_output_dir."""
        for d in (getattr(self, "last_dir", None),
                  getattr(self, "last_output_dir", None)):
            if d and os.path.isdir(d):
                return d
        return str(Path.home())

    def _default_dm_pdf_path(self) -> Path:
        """Путь по умолчанию для PDF этикеток: папка «Загрузки» + имя с датой."""
        import datetime
        home = Path.home()
        folder = home / "Downloads"
        if not folder.is_dir():
            folder = home
        stamp = datetime.datetime.now().strftime("%Y%m%d_%H%M%S")
        return folder / f"DCTools_этикетки_{stamp}.pdf"

    def _remember_dir(self, path: str) -> None:
        """Запоминает последнюю открытую папку, если она существует."""
        try:
            p = str(path)
            if p and os.path.isdir(p):
                self.last_dir = p
        except Exception:
            pass

    def _select_dm_folder(self) -> None:
        folder = filedialog.askdirectory(
            title="Выберите папку с файлами кодов (CSV/PDF)",
            initialdir=self._dialog_initial_dir(),
        )
        if not folder:
            return
        root = Path(folder)
        files = [
            p for p in root.rglob("*")
            if p.is_file() and p.suffix.lower() in (".csv", ".txt", ".pdf")
        ]
        if not files:
            messagebox.showerror("Ошибка", f"В папке не найдено CSV/TXT/PDF-файлов:\n{folder}")
            return
        self._set_dm_csv_files(sorted(files, key=lambda p: str(p).casefold()))
        self._remember_dir(folder)

    def _select_dm_pdf(self) -> None:
        selected = filedialog.asksaveasfilename(
            title="Куда сохранить PDF",
            initialdir=self._dialog_initial_dir(),
            initialfile="Коды_DataMatrix.pdf",
            defaultextension=".pdf",
            filetypes=(("PDF files", "*.pdf"), ("All files", "*.*")),
            confirmoverwrite=False,
        )
        if selected:
            self.dm_pdf_var.set(selected)
            self._remember_dir(str(Path(selected).parent))

    def _open_dm_pdf(self) -> None:
        """Открывает сгенерированный PDF-файл."""
        if getattr(self, "_generating", False):
            messagebox.showinfo("Пожалуйста, подождите", "Идёт генерация PDF, дождитесь завершения.")
            return
        # открываем фактически созданный файл (мог появиться суффикс _1, _2)
        if getattr(self, "_last_generated_pdf", None) is not None:
            path = Path(self._last_generated_pdf)
            if path.is_file():
                try:
                    os.startfile(str(path))  # type: ignore[attr-defined]
                except Exception as exc:
                    messagebox.showerror("Ошибка", f"Не удалось открыть PDF:\n{exc}")
                return
        out_path = self.dm_pdf_var.get().strip()
        if not out_path:
            messagebox.showerror("Ошибка", "Сначала укажите путь к PDF-файлу")
            return
        path = Path(out_path)
        if not path.is_file():
            messagebox.showerror(
                "Ошибка",
                f"PDF-файл не найден:\n{path}\n\nСначала сгенерируйте PDF.",
            )
            return
        try:
            os.startfile(str(path))  # type: ignore[attr-defined]
        except Exception as exc:
            messagebox.showerror("Ошибка", f"Не удалось открыть PDF:\n{exc}")

    @staticmethod
    def _resolve_saved_pdf(output_pdf: Path) -> str:
        """Возвращает путь, по которому на самом деле сохранён PDF.

        Устаревший хелпер: реальный путь теперь возвращает сама функция
        generate_label_pdf (третьим значением), поэтому он больше не
        используется. Оставлен для обратной совместимости внешнего кода.
        """
        save_path = output_pdf
        n = 1
        while save_path.exists():
            save_path = output_pdf.with_stem(f"{output_pdf.stem}_{n}")
            n += 1
        return str(save_path)

    def _open_dm_output_folder(self) -> None:
        """Открывает папку, где сохраняется/был сохранён PDF."""
        out_path = self.dm_pdf_var.get().strip()
        if out_path:
            folder = Path(out_path).parent
            if folder.is_dir():
                os.startfile(str(folder))  # type: ignore[attr-defined]
                return
        # если путь не задан — открываем последнюю папку вывода или домашнюю
        folder = self.last_output_dir or str(Path.home())
        if os.path.isdir(folder):
            os.startfile(str(folder))  # type: ignore[attr-defined]
        else:
            messagebox.showerror("Ошибка", "Папка не найдена")

    def _export_dm_png(self) -> None:
        """Экспортирует каждую этикетку как отдельный PNG в выбранную папку."""
        from converter import export_labels_png, parse_csv_codes

        if getattr(self, "_generating", False):
            messagebox.showinfo("Экспорт PNG", "Дождитесь завершения текущей операции.")
            return
        files = getattr(self, "_dm_csv_files", None) or []
        if not files:
            single = self.dm_csv_var.get().strip()
            if single:
                files = [Path(single)]
        if not files:
            messagebox.showerror("Ошибка", "Сначала выберите файл(ы) с кодами")
            return
        missing = [str(f) for f in files if not f.is_file()]
        if missing:
            messagebox.showerror("Ошибка", f"Файл не найден:\n" + "\n".join(missing))
            return
        out_dir = filedialog.askdirectory(
            title="Куда сохранить PNG-этикетки",
            initialdir=self._dialog_initial_dir(),
        )
        if not out_dir:
            return
        self._remember_dir(out_dir)

        bad_date = self._check_bad_date()
        if bad_date:
            messagebox.showerror("Ошибка", f"Неверная дата: {bad_date}")
            return

        try:
            size_w, size_h = self._parse_label_size(self.dm_label_size_var.get())
        except ValueError:
            messagebox.showerror("Ошибка", "Выберите корректный размер этикетки")
            return
        try:
            csv_text = self._collect_dm_csv_text()
        except Exception as exc:
            messagebox.showerror("Ошибка", f"Не удалось прочитать файлы с кодами:\n{exc}")
            return
        total_codes = len(parse_csv_codes(csv_text))

        self.dm_status_var.set("Экспорт PNG...")
        self.dm_exportpng_button.configure(state="disabled")
        self._generating = True
        self._cancel_event = threading.Event()
        self._dm_progress_state = [0, total_codes]
        self._open_progress_dialog("Экспорт PNG", total_codes)

        # Собираем настройки в главном потоке (Tk-переменные нельзя читать
        # из фонового потока)
        settings = {
            "size_w": size_w,
            "size_h": size_h,
            "heading": self.dm_name_var.get().strip(),
            "production_date": self.dm_date_var.get().strip(),
            "expiry": self.dm_expiry_var.get().strip(),
            "batch": self.dm_batch_var.get().strip(),
            "show_date": bool(self.dm_show_date_var.get()),
            "show_expiry": bool(self.dm_show_expiry_var.get()),
            "show_batch": bool(self.dm_show_batch_var.get()),
            "show_code": bool(self.dm_show_code_var.get()),
            "use_short": bool(self.dm_show_short_var.get()),
            "code_pos": self._code_pos_value(),
            "bold_name": bool(self.dm_bold_name_var.get()),
            "bold_date": bool(self.dm_bold_date_var.get()),
            "bold_expiry": bool(self.dm_bold_expiry_var.get()),
            "bold_batch": bool(self.dm_bold_batch_var.get()),
            "bold_code": bool(self.dm_bold_code_var.get()),
            "size_name": _float_or_none(self.dm_size_name_var.get()),
            "size_date": _float_or_none(self.dm_size_date_var.get()),
            "size_expiry": _float_or_none(self.dm_size_expiry_var.get()),
            "size_batch": _float_or_none(self.dm_size_batch_var.get()),
            "size_code": _float_or_none(self.dm_size_code_var.get()),
        }

        def work() -> None:
            import time as _time
            _start = _time.perf_counter()
            try:
                saved, err = export_labels_png(
                    csv_text,
                    Path(out_dir),
                    label_w_mm=size_w,
                    label_h_mm=size_h,
                    heading=settings["heading"],
                    production_date=settings["production_date"],
                    expiry=settings["expiry"],
                    batch=settings["batch"],
                    show_date=settings["show_date"],
                    show_expiry=settings["show_expiry"],
                    show_batch=settings["show_batch"],
                    show_code=settings["show_code"],
                    use_short=settings["use_short"],
                    dpi=300,
                    bold_name=settings["bold_name"],
                    bold_date=settings["bold_date"],
                    bold_expiry=settings["bold_expiry"],
                    bold_batch=settings["bold_batch"],
                    bold_code=settings["bold_code"],
                    size_name=settings["size_name"],
                    size_date=settings["size_date"],
                    size_expiry=settings["size_expiry"],
                    size_batch=settings["size_batch"],
                    size_code=settings["size_code"],
                    code_pos=settings["code_pos"],
                    progress_cb=lambda done, total: self._on_progress_state(done, total),
                    cancel_event=self._cancel_event,
                )
                self.events.put(("dm_png_exported", {
                    "saved": int(saved),
                    "err": err or "",
                    "total_codes": total_codes,
                    "out_dir": str(out_dir),
                    "duration_sec": _time.perf_counter() - _start,
                }))
            except Exception as exc:
                self.events.put(("dm_png_exported", {
                    "saved": 0,
                    "err": f"Ошибка: {exc}" if str(exc) else "Ошибка экспорта PNG",
                    "total_codes": total_codes,
                    "out_dir": str(out_dir),
                    "duration_sec": _time.perf_counter() - _start,
                }))

        threading.Thread(target=work, daemon=True).start()

    def _check_dm_codes(self) -> None:
        """Проверяет коды из выбранных CSV/PDF: структуру, дубликаты.
        Показывает результат в журнале и всплывающим окном."""
        from converter import parse_csv_codes
        try:
            csv_text = self._collect_dm_csv_text()
        except Exception as exc:
            messagebox.showerror("Ошибка", f"Не удалось прочитать файлы с кодами:\n{exc}")
            return
        codes = parse_csv_codes(csv_text)
        if not codes:
            messagebox.showinfo("Проверка", "В выбранных файлах нет кодов.")
            return

        details = validate_codes(codes)
        total = len(details)
        ok = sum(1 for d in details if not d["problems"])
        bad = [d for d in details if d["problems"]]
        duplicates = sum(1 for d in details if d["is_duplicate"])

        lines = ["=== Проверка кодов ===", f"Всего кодов: {total}", f"Корректных: {ok}",
                 f"С проблемами: {len(bad)}", f"Дубликатов: {duplicates}"]
        if bad:
            lines.append("")
            lines.append("Проблемные коды:")
            for d in bad:
                detail = "; ".join(d["problems"])
                lines.append(f"  №{d['index']}: {detail}")
                self._log_op(f"Проверка: код №{d['index']} — {detail}")
        text = "\n".join(lines)

        self._global_log(text)
        self.dm_status_var.set(f"Проверка: {ok} из {total} корректных")

        if bad:
            messagebox.showwarning(
                "Проверка",
                f"Всего кодов: {total}\nКорректных: {ok}\n"
                f"С проблемами: {len(bad)}\nДубликатов: {duplicates}\n\n"
                f"{text.split(chr(10) + chr(10), 1)[1]}\n\nПодробности в журнале.",
            )
        else:
            messagebox.showinfo(
                "Проверка",
                f"Всего кодов: {total}\nКорректных: {ok}\nВсе коды валидны.",
            )
        self._log_op(
            f"Проверка кодов: всего {total}, корректных {ok}, "
            f"с проблемами {len(bad)}, дублей {duplicates}"
        )

    def _decode_code_fields(self, code: str) -> list[tuple[str, str]]:
        """Разбирает полный код маркировки на поля AI 01/21/91/92.
        Возвращает список (название, значение)."""
        GS_CHAR = "\x1d"
        fields: list[tuple[str, str]] = []
        rest = code
        if rest.startswith("01"):
            gtin = rest[2:16]
            rest = rest[16:]
            fields.append(("GTIN (01)", gtin))
        if rest.startswith("21"):
            serial = rest[2:]
            if GS_CHAR in serial:
                serial = serial.split(GS_CHAR, 1)[0]
            fields.append(("Серийный номер (21)", serial))
        for part in code.split(GS_CHAR):
            if part.startswith("91"):
                fields.append(("Криптоключ (91)", part[2:]))
            elif part.startswith("92"):
                fields.append(("Цифровая подпись (92)", part[2:]))
        return fields

    def _show_code_details(self, code: str) -> None:
        """Открывает окно с расшифровкой полей кода маркировки."""
        code = (code or "").strip().strip('"')
        if not code:
            messagebox.showinfo("Расшифровка кода", "Введите/выберите код маркировки.")
            return
        fields = self._decode_code_fields(code)
        if not fields:
            messagebox.showinfo(
                "Расшифровка кода",
                "Не удалось распознать структуру кода.\nОжидается 01+GTIN+21+серия(+91+92).",
            )
            return

        dialog = tk.Toplevel(self.root)
        self._add_dialog_logo(dialog)
        dialog.title("Расшифровка кода")
        dialog.geometry("720x420")
        dialog.minsize(480, 260)
        dialog.transient(self.root)
        dialog.grab_set()

        dark = self.dark_var.get()
        bg = "#1f1f1f" if dark else "#f0f0f0"
        fg = "#e8e8e8" if dark else "#000000"
        dialog.configure(bg=bg)

        body = ttk.Frame(dialog)
        body.pack(fill="both", expand=True, padx=12, pady=10)
        body.columnconfigure(1, weight=1)

        ttk.Label(body, text="Полный код:").grid(row=0, column=0, sticky="nw",
                                                 padx=(0, 8), pady=(0, 8))
        self._detail_code_var = tk.StringVar(value=code)
        code_entry = ttk.Entry(body, textvariable=self._detail_code_var)
        code_entry.grid(row=0, column=1, sticky="ew", pady=(0, 8))

        for i, (label, value) in enumerate(fields, start=1):
            ttk.Label(body, text=label + ":").grid(
                row=i, column=0, sticky="nw", padx=(0, 8), pady=2
            )
            val_entry = ttk.Entry(body)
            val_entry.insert(0, value)
            val_entry.configure(state="disabled")
            val_entry.grid(row=i, column=1, sticky="ew", pady=2)

        buttons = ttk.Frame(dialog)
        buttons.pack(fill="x", padx=12, pady=(0, 10))

        def copy_code() -> None:
            self.root.clipboard_clear()
            self.root.clipboard_append(self._detail_code_var.get())
            self.dm_status_var.set("Код скопирован")

        self._rbtn(buttons, text="Копировать код", command=copy_code,
                   style="Info", padding=(12, 6)).pack(side="left")
        self._rbtn(buttons, text="Закрыть", command=dialog.destroy,
                   style="Neutral", padding=(12, 6)).pack(
            side="left", padx=(8, 0)
        )
        self._theme_dialog(dialog)
        dialog.after(10, lambda: dialog.lift())

    def _show_details_for_line(self, line: str) -> None:
        """По клику/двойному клику по строке журнала открывает расшифровку,
        если в строке найден код маркировки."""
        for token in line.split():
            if token.startswith("01") and len(token) >= 16:
                self._show_code_details(token)
                return

    def _on_dm_log_double(self, event) -> None:
        """Обрабатывает двойной клик по журналу: открывает расшифровку кода
        из строки под курсором, если там есть код маркировки."""
        try:
            index = self.global_log.index(f"@{event.x},{event.y}")
            line = self.global_log.get(f"{index} linestart", f"{index} lineend")
        except Exception:
            line = ""
        if line:
            self._show_details_for_line(line)

    def _manual_code_generate(self) -> None:
        """Генерирует DataMatrix по вручную введённому коду маркировки.

        Переносит код из поля «Код маркировки» во вкладку «Быстрый DataMatrix»
        и запускает генерацию там (механизм тот же, что у кнопки «Проверить»
        в «Быстром DataMatrix»).
        """
        code = getattr(self, "dm_manual_code_var", None)
        if code is None:
            return
        raw = code.get().strip()
        if not raw:
            messagebox.showwarning(
                "Ручной ввод", "Введите код маркировки в поле «Код маркировки».")
            return
        self._set_quick_code(raw)
        self._select_tab("Быстрый DataMatrix")
        self._quick_generate()

    def _collect_dm_csv_text(self) -> str:
        """Возвращает объединённый текст кодов из выбранных CSV/PDF-файлов."""
        files = getattr(self, "_dm_csv_files", None) or []
        if not files:
            single = self.dm_csv_var.get().strip()
            if single:
                files = [Path(single)]
        parts = []
        for f in files:
            if f.suffix.lower() == ".pdf":
                text = self._codes_text_from_pdf(f)
            else:
                text = f.read_text(encoding="utf-8-sig", errors="replace").rstrip("\r\n")
            if text:
                parts.append(text)
        return "\n".join(parts)

    def _codes_text_from_pdf(self, pdf_path: Path) -> str:
        """Декодирует DataMatrix-коды из PDF и возвращает их построчно.

        Результат кешируется по пути, размеру и дате изменения файла:
        предпросмотр запрашивает коды часто, а декодировать PDF каждый раз
        слишком долго."""
        try:
            stat = pdf_path.stat()
            key = (str(pdf_path), stat.st_size, stat.st_mtime_ns)
        except OSError:
            key = (str(pdf_path), 0, 0)
        cache = getattr(self, "_dm_pdf_text_cache", None)
        if cache is None:
            cache = self._dm_pdf_text_cache = {}
        if key in cache:
            return cache[key]
        from converter import decode_pdf_codes
        codes = decode_pdf_codes(pdf_path)
        text = "\n".join(codes)
        cache[key] = text
        return text

    def _check_bad_date(self) -> str:
        """Возвращает текст ошибки, если поле даты производства или срока
        годности заполнено и невалидно; подсвечивает поля красным.
        Иначе возвращает пустую строку."""
        self._mark_date_status()
        self._mark_expiry_status()
        reason = self._invalid_date_reason() or self._invalid_expiry_reason()
        return reason or ""

    def _generate_dm_pdf(self) -> None:
        if getattr(self, "_generating", False):
            messagebox.showinfo("Генерация", "Дождитесь завершения текущей операции.")
            return
        out_path = self.dm_pdf_var.get().strip()
        files = getattr(self, "_dm_csv_files", None) or []
        if not files:
            single = self.dm_csv_var.get().strip()
            if single:
                files = [Path(single)]
        if not files:
            messagebox.showerror("Ошибка", "Не выбран ни один файл с кодами")
            return
        if not out_path:
            out_path = str(self._default_dm_pdf_path())
            self.dm_pdf_var.set(out_path)
        out_path = Path(out_path)
        missing = [str(f) for f in files if not f.is_file()]
        if missing:
            messagebox.showerror(
                "Ошибка", f"Файл не найден:\n" + "\n".join(missing)
            )
            return
        bad_date = self._check_bad_date()
        if bad_date:
            messagebox.showerror("Ошибка", f"Неверная дата: {bad_date}")
            return

        try:
            size_w, size_h = self._parse_label_size(self.dm_label_size_var.get())
        except ValueError:
            messagebox.showerror("Ошибка", "Выберите корректный размер этикетки")
            return

        def _append_log(text: str) -> None:
            self._global_log(str(text).rstrip())

        try:
            csv_text = self._collect_dm_csv_text()
        except Exception as exc:
            messagebox.showerror("Ошибка", f"Не удалось прочитать файлы с кодами:\n{exc}")
            return

        from converter import parse_csv_codes
        all_codes = parse_csv_codes(csv_text)
        total_codes = len(all_codes)

        self.dm_status_var.set(f"Генерация (всего: {total_codes})...")
        self.dm_generate_button.configure(state="disabled")
        self._generating = True
        self._cancel_event = threading.Event()
        self._dm_progress_state = [0, total_codes]  # (done, total) обновляется из потока
        self.dm_progress.configure(value=0)
        self.dm_progress_label.configure(text=f"0 из {total_codes}")
        self._open_progress_dialog("Генерация PDF", total_codes)

        def _poll_progress() -> None:
            if not self._generating:
                return
            done, total = self._dm_progress_state
            pct = int(done * 100.0 / total) if total else 0
            self.dm_progress.configure(value=pct)
            self.dm_progress_label.configure(text=f"Обработано: {done} из {total}")
            self.root.after(100, _poll_progress)
        self.root.after(100, _poll_progress)

        # Собираем в ГЛАВНОМ потоке все значения настроек и диагностику:
        # обращаться к Tk-переменным или вызывать root.after из фонового
        # потока нельзя (RuntimeError: main thread is not in main loop).
        settings = {
            "size_w": size_w,
            "size_h": size_h,
            "scale": self._dm_scale_for(size_w),
            "heading": self.dm_name_var.get().strip(),
            "production_date": self.dm_date_var.get().strip(),
            "expiry": self.dm_expiry_var.get().strip(),
            "batch": self.dm_batch_var.get().strip(),
            "show_date": bool(self.dm_show_date_var.get()),
            "show_expiry": bool(self.dm_show_expiry_var.get()),
            "show_batch": bool(self.dm_show_batch_var.get()),
            "show_code": bool(self.dm_show_code_var.get()),
            "use_short": bool(self.dm_show_short_var.get()),
            "code_pos": self._code_pos_value(),
            "bold_name": bool(self.dm_bold_name_var.get()),
            "bold_date": bool(self.dm_bold_date_var.get()),
            "bold_expiry": bool(self.dm_bold_expiry_var.get()),
            "bold_batch": bool(self.dm_bold_batch_var.get()),
            "bold_code": bool(self.dm_bold_code_var.get()),
            "size_name": _float_or_none(self.dm_size_name_var.get()),
            "size_date": _float_or_none(self.dm_size_date_var.get()),
            "size_expiry": _float_or_none(self.dm_size_expiry_var.get()),
            "size_batch": _float_or_none(self.dm_size_batch_var.get()),
            "size_code": _float_or_none(self.dm_size_code_var.get()),
            "diag": {
                "size_mm": [size_w, size_h],
                "production_date": self.dm_date_var.get().strip(),
                "expiry": self.dm_expiry_var.get().strip(),
                "batch": self.dm_batch_var.get().strip(),
                "show_date": bool(self.dm_show_date_var.get()),
                "show_expiry": bool(self.dm_show_expiry_var.get()),
                "show_batch": bool(self.dm_show_batch_var.get()),
                "show_code": bool(self.dm_show_code_var.get()),
                "use_short": bool(self.dm_show_short_var.get()),
            "code_pos": self._code_pos_value(),
                "codes": total_codes,
            },
        }

        def work() -> None:
            import time as _time
            _start = _time.perf_counter()
            try:
                def _on_progress(done, total):
                    self._on_progress_state(done, total)
                pages, err, save_path = generate_label_pdf(
                    csv_text,
                    out_path,
                    label_w_mm=size_w,
                    label_h_mm=size_h,
                    heading=settings["heading"],
                    production_date=settings["production_date"],
                    expiry=settings["expiry"],
                    batch=settings["batch"],
                    show_date=settings["show_date"],
                    show_expiry=settings["show_expiry"],
                    show_batch=settings["show_batch"],
                    show_code=settings["show_code"],
                    use_short=settings["use_short"],
                    scale=settings["scale"],
                    bold_name=settings["bold_name"],
                    bold_date=settings["bold_date"],
                    bold_expiry=settings["bold_expiry"],
                    bold_batch=settings["bold_batch"],
                    bold_code=settings["bold_code"],
                    size_name=settings["size_name"],
                    size_date=settings["size_date"],
                    size_expiry=settings["size_expiry"],
                    size_batch=settings["size_batch"],
                    size_code=settings["size_code"],
                    code_pos=settings["code_pos"],
                    progress_cb=_on_progress,
                    cancel_event=self._cancel_event,
                )
                # реальный путь сохранения (учитывает копии с номером вместо
                # перезаписи, если файл уже существовал) — напрямую ОТ generator
                actual = save_path or out_path
                # Результат передаём в главный поток через очередь событий;
                # там же обновляем GUI, статус и авто-открытие.
                self.events.put(("dm_generated", {
                    "pages": pages,
                    "err": err or "",
                    "save_path": str(actual),
                    "total_codes": total_codes,
                    "out_path": str(out_path),
                    "duration_sec": _time.perf_counter() - _start,
                    "diag": settings["diag"],
                }))
            except Exception as exc:
                self.events.put(("dm_generated", {
                    "pages": 0,
                    "err": f"Ошибка: {exc}" if str(exc) else "Ошибка генерации PDF",
                    "save_path": str(out_path),
                    "total_codes": total_codes,
                    "out_path": str(out_path),
                    "duration_sec": _time.perf_counter() - _start,
                    "diag": settings["diag"],
                }))

        threading.Thread(target=work, daemon=True).start()

    def _on_progress_state(self, done: int, total: int) -> None:
        """Обновляет состояние прогресса (безопасно вызывается из потока)."""
        self._dm_progress_state[0] = done
        self._dm_progress_state[1] = total

    def _dm_generate_text_label(self) -> None:
        """Генерирует одну этикетку только из текстовых полей (без DataMatrix).

        Использует тот же набор полей, что и обычная генерация (дата
        производства, срок годности, партия, наименование), но без кода:
        на этикетку выводится только текст. Сохраняет PDF рядом с указанным
        путём или во временную папку, если путь не задан.
        """
        from converter import parse_csv_codes
        _docstr = None

        out_path = self.dm_pdf_var.get().strip()

        # валидация дат через общий механизм вкладки
        bad_date = self._check_bad_date()
        if bad_date:
            messagebox.showerror("Ошибка", f"Неверная дата: {bad_date}")
            return

        # размер этикетки
        try:
            size_w, size_h = self._parse_label_size(self.dm_label_size_var.get())
        except ValueError:
            messagebox.showerror("Ошибка", "Выберите корректный размер этикетки")
            return

        def _f(v: str) -> float | None:
            try:
                x = float(v)
                return x if x > 0 else None
            except (ValueError, TypeError):
                return None

        settings = {
            "size_w": size_w,
            "size_h": size_h,
            "heading": self.dm_name_var.get().strip(),
            "production_date": self.dm_date_var.get().strip(),
            "expiry": self.dm_expiry_var.get().strip(),
            "batch": self.dm_batch_var.get().strip(),
            "show_date": bool(self.dm_show_date_var.get()),
            "show_expiry": bool(self.dm_show_expiry_var.get()),
            "show_batch": bool(self.dm_show_batch_var.get()),
            "bold_name": bool(self.dm_bold_name_var.get()),
            "bold_date": bool(self.dm_bold_date_var.get()),
            "bold_expiry": bool(self.dm_bold_expiry_var.get()),
            "bold_batch": bool(self.dm_bold_batch_var.get()),
            "size_name": _f(self.dm_size_name_var.get()),
            "size_date": _f(self.dm_size_date_var.get()),
            "size_expiry": _f(self.dm_size_expiry_var.get()),
            "size_batch": _f(self.dm_size_batch_var.get()),
        }

        # путь: если не указан — временная папка
        save_path = Path(out_path) if out_path.strip() else None
        if save_path is None:
            import tempfile
            save_path = Path(tempfile.gettempdir()) / "dctools_label_without_dm.pdf"
        save_path.parent.mkdir(parents=True, exist_ok=True)

        self.dm_status_var.set("Генерация этикетки без DataMatrix...")
        self.dm_textlabel_button.configure(state="disabled")

        def work() -> None:
            from converter import generate_ean_label_pdf
            try:
                pages, err, sp = generate_ean_label_pdf(
                    save_path,
                    label_w_mm=settings["size_w"],
                    label_h_mm=settings["size_h"],
                    gtin="",
                    name=settings["heading"],
                    production_date=settings["production_date"] if settings["show_date"] else "",
                    expiry=settings["expiry"] if settings["show_expiry"] else "",
                    batch=settings["batch"] if settings["show_batch"] else "",
                    heading="",
                    bold_name=settings["bold_name"],
                    bold_date=settings["bold_date"],
                    bold_expiry=settings["bold_expiry"],
                    bold_batch=settings["bold_batch"],
                    size_name=settings["size_name"],
                    size_date=settings["size_date"],
                    size_expiry=settings["size_expiry"],
                    size_batch=settings["size_batch"],
                )
                self.events.put(("dm_textlabel_done", {
                    "pages": pages,
                    "err": err or "",
                    "save_path": str(sp or save_path),
                }))
            except Exception as exc:
                self.events.put(("dm_textlabel_done", {
                    "pages": 0,
                    "err": str(exc) or "Ошибка генерации этикетки",
                    "save_path": str(save_path),
                }))

        threading.Thread(target=work, daemon=True).start()

    def _handle_dm_textlabel_done(self, payload: dict) -> None:
        """Обработчик завершения генерации текстовой этикетки (без DataMatrix)."""
        self.dm_textlabel_button.configure(state="normal")
        pages = payload["pages"]
        err = payload["err"]
        save_path = payload["save_path"]
        if err:
            self.dm_status_var.set(err)
            messagebox.showerror("Ошибка", err)
            return
        if pages == 0:
            self.dm_status_var.set("Этикетка не создана.")
            return
        self.dm_status_var.set(f"Этикетка создана: {save_path}")
        messagebox.showinfo(
            "Этикетка без ДМ",
            f"Этикетка создана:\n{save_path}\n\n"
            "Открыть сейчас?",
        )
        self._dm_open_if_confirmed(save_path)

    def _dm_open_if_confirmed(self, path: str) -> None:
        """Открывает созданный PDF штатной программой просмотра."""
        try:
            os.startfile(str(Path(path)))  # type: ignore[attr-defined]
        except Exception:
            pass

    def _open_progress_dialog(self, title: str, total: int) -> None:
        """Показывает модальное окно прогресса генерации с кнопкой «Отмена».

        Создаётся дочернее модальное окно (grab_set) с прогресс-баром и кнопкой
        «Отмена», которая ставит self._cancel_event. Окно закрывается вызовом
        self._close_progress_dialog() по завершении генерации.
        """
        if hasattr(self, "_progress_win") and self._progress_win is not None:
            try:
                self._progress_win.destroy()
            except Exception:
                pass
        win = tk.Toplevel(self.root)
        self._add_dialog_logo(win)
        win.title(title)
        win.resizable(False, False)
        win.transient(self.root)
        win.grab_set()
        win.protocol("WM_DELETE_WINDOW", self._cancel_and_close_progress)
        ttk.Label(win, text=title).pack(padx=16, pady=(12, 4))
        bar = ttk.Progressbar(win, mode="determinate", maximum=1000, length=360)
        bar.pack(padx=16, pady=4)
        info = ttk.Label(win, text="Подготовка…")
        info.pack(padx=16, pady=4)
        btns = ttk.Frame(win)
        btns.pack(pady=8)
        cancel_btn = self._rbtn(btns, text="Отмена", style="Danger",
                                padding=(14, 6),
                                command=self._cancel_and_close_progress)
        cancel_btn.pack()
        self._theme_dialog(win)
        self._progress_win = win
        self._progress_bar = bar
        self._progress_info = info
        self._progress_total = total or 1
        self._progress_done = 0
        self._progress_opened_at = time.monotonic()
        self._poll_progress_dialog()

    def _poll_progress_dialog(self) -> None:
        """Обновляет прогресс-бар модального окна (вызывается по таймеру)."""
        win = getattr(self, "_progress_win", None)
        if win is None or not win.winfo_exists():
            return
        done, total = self._dm_progress_state
        self._progress_done = done
        self._progress_total = total or 1
        pct = int(done * 1000.0 / self._progress_total)
        try:
            self._progress_bar.configure(value=pct)
            self._progress_info.configure(text=f"Обработано: {done} из {total}")
        except Exception:
            pass
        self.root.after(100, self._poll_progress_dialog)

    def _cancel_and_close_progress(self) -> None:
        """Кнопка «Отмена»: ставит флаг отмены и закрывает модальное окно."""
        try:
            self._cancel_event.set()
        except Exception:
            pass
        self._close_progress_dialog()

    def _close_progress_dialog(self) -> None:
        """Закрывает окно прогресса и снимает блокировку главного окна."""
        # Быстрая генерация не должна «мигнуть» окном незаметно: держим его
        # на экране минимум ~0.45 с, чтобы пользователь успел его увидеть.
        opened_at = getattr(self, "_progress_opened_at", None)
        if opened_at is not None:
            remain = 0.45 - (time.monotonic() - opened_at)
            if remain > 0:
                self.root.after(int(remain * 1000), self._close_progress_dialog)
                return
        self._progress_opened_at = None
        win = getattr(self, "_progress_win", None)
        if win is None:
            return
        try:
            if win.winfo_exists():
                win.grab_release()
                win.destroy()
        except Exception:
            pass
        self._progress_win = None

    def _parse_label_size(self, label: str) -> tuple[float, float]:
        """Разбирает строку вида '58 × 40' в (ширина, высота) в мм."""
        return parse_label_size(label)

    def _dm_scale_for(self, size_w: float) -> int:
        """Масштаб Zint (множитель модуля) под ширину этикетки."""
        return dm_scale_for(size_w)

    def _code_pos_value(self) -> str:
        """Расположение DataMatrix на этикетке: center / left / right."""
        return {
            "По центру": "center",
            "Слева": "left",
            "Справа": "right",
        }.get(self.dm_code_pos_var.get(), "center")

    def _on_dm_group_change(self, _event=None) -> None:
        """Подсказка по требуемому размеру/элементу кода и подбор размеров."""
        group = self.dm_group_var.get()
        hint = {
            "Медизделия": "Мин. элемент кода 0,255–0,680 мм",
            "Духи/парфюмерия": "Мин. элемент кода 0,255–0,615 мм",
            "Косметика": "Мин. элемент кода 0,255–0,615 мм; удобен формат 25×25",
            "Лёгкая промышленность": "Мин. элемент кода 0,255–0,680 мм (ППРФ №1956)",
            "Антисептики": "Мин. элемент кода 0,255–0,615 мм",
        }.get(group)
        if hasattr(self, "dm_size_combo"):
            sizes = self._sizes_for_group(group)
            self.dm_size_combo.configure(values=sizes)
            if self.dm_label_size_var.get() not in sizes:
                self.dm_label_size_var.set(sizes[0] if sizes else "58 × 40")
        if hint:
            self.dm_status_var.set(hint)
        self._update_live_mock()

    def _print_dm_pdf(self) -> None:
        """Печатает этикетки: строит PDF во временный файл и отправляет на
        печать штатным диалогом Windows."""
        from converter import generate_label_pdf, print_pdf_windows

        if getattr(self, "_generating", False):
            messagebox.showinfo("Печать", "Дождитесь завершения текущей операции.")
            return
        files = getattr(self, "_dm_csv_files", None) or []
        if not files:
            single = self.dm_csv_var.get().strip()
            if single:
                files = [Path(single)]
        if not files:
            messagebox.showerror("Ошибка", "Сначала выберите файл(ы) с кодами")
            return
        missing = [str(f) for f in files if not f.is_file()]
        if missing:
            messagebox.showerror("Ошибка", f"Файл не найден:\n" + "\n".join(missing))
            return
        try:
            # читаем файлы в главном потоке: из фонового потока Tk-переменные
            # (dm_csv_var) читать нельзя
            csv_text = self._collect_dm_csv_text()
        except Exception as exc:
            messagebox.showerror("Ошибка", f"Не удалось прочитать файлы с кодами:\n{exc}")
            return
        bad_date = self._check_bad_date()
        if bad_date:
            messagebox.showerror("Ошибка", f"Неверная дата: {bad_date}")
            return

        try:
            size_w, size_h = self._parse_label_size(self.dm_label_size_var.get())
        except ValueError:
            messagebox.showerror("Ошибка", "Выберите корректный размер этикетки")
            return

        self.dm_status_var.set("Подготовка к печати...")
        self.dm_print_button.configure(state="disabled")
        self._generating = True
        self._cancel_event = threading.Event()

        # Собираем настройки в главном потоке (Tk-переменные нельзя читать
        # из фонового потока)
        settings = {
            "size_w": size_w,
            "size_h": size_h,
            "scale": self._dm_scale_for(size_w),
            "heading": self.dm_name_var.get().strip(),
            "production_date": self.dm_date_var.get().strip(),
            "expiry": self.dm_expiry_var.get().strip(),
            "batch": self.dm_batch_var.get().strip(),
            "show_date": bool(self.dm_show_date_var.get()),
            "show_expiry": bool(self.dm_show_expiry_var.get()),
            "show_batch": bool(self.dm_show_batch_var.get()),
            "show_code": bool(self.dm_show_code_var.get()),
            "use_short": bool(self.dm_show_short_var.get()),
            "code_pos": self._code_pos_value(),
        }

        def work() -> None:
            import tempfile
            import traceback
            import time as _time
            _start = _time.perf_counter()
            tmp_pdf = Path(tempfile.gettempdir()) / "delfin_dm_print.pdf"
            try:
                # удаляем временный PDF от прошлой печати, чтобы get save_path
                # не ушёл в _1, _2 и т.д.
                if tmp_pdf.exists():
                    tmp_pdf.unlink()
                pages, err, _save_path = generate_label_pdf(
                    csv_text,
                    tmp_pdf,
                    label_w_mm=size_w,
                    label_h_mm=size_h,
                    heading=settings["heading"],
                    production_date=settings["production_date"],
                    expiry=settings["expiry"],
                    batch=settings["batch"],
                    show_date=settings["show_date"],
                    show_expiry=settings["show_expiry"],
                    show_batch=settings["show_batch"],
                    show_code=settings["show_code"],
                    use_short=settings["use_short"],
                    scale=settings["scale"],
                    code_pos=settings["code_pos"],
                )
                actual = _save_path or tmp_pdf
                self.events.put(("dm_printed", {
                    "pages": pages,
                    "err": err or "",
                    "tmp_pdf": str(tmp_pdf),
                    "save_path": str(actual),
                    "duration_sec": _time.perf_counter() - _start,
                }))
            except Exception as exc:
                self.events.put(("dm_printed", {
                    "pages": 0,
                    "err": f"Ошибка: {exc}" if str(exc) else "Ошибка печати",
                    "tmp_pdf": str(tmp_pdf),
                    "save_path": str(tmp_pdf),
                    "duration_sec": _time.perf_counter() - _start,
                }))

        threading.Thread(target=work, daemon=True).start()

    def _clean_code_input(self, raw: str) -> str:
        """Нормализует введённый код: убирает пробелы вокруг и символ разделителя,
        который пользователь мог вставить как переведённый GS (Unicode) или ASCII."""
        code = raw.strip()
        # замена визуальных вариантов разделителя на стандартный GS (\x1d)
        code = code.replace("\u29f8", "\x1d").replace("<>", "\x1d").replace("<GS>", "\x1d")
        return code

    def _is_short_code(self, code: str) -> bool:
        """Проверяет, является ли код укороченным кодом идентификации:
        ровно 01+GTIN(14)+21+серия без криптохвоста 91/92 и без разделителей GS
        (обычный формат кодов из этикеток вкладки «Этикетки DataMatrix»)."""
        text = code.strip()
        if not text.startswith("01"):
            return False
        if len(text) < 16 + 2 + 1:
            return False
        gtin = text[2:16]
        if not gtin.isdigit() or len(gtin) != 14:
            return False
        rest = text[16:]
        if not rest.startswith("21"):
            return False
        serial = rest[2:]
        if not serial:
            return False
        # если после серии есть GS или хвост 91/92 — это не укороченный (короткий)
        if "\x1d" in serial:
            return False
        if serial.startswith("91") or serial.startswith("92"):
            return False
        return True

    def _quick_code_get(self) -> str:
        """Читает введённый код из многострочного поля (берёт первую строку)."""
        if not hasattr(self, "quick_code_text"):
            return self.quick_code_var.get()
        text = self.quick_code_text.get("1.0", "end-1c")
        return text.splitlines()[0] if text.splitlines() else ""

    def _on_quick_code_change(self, _event: object = None) -> None:
        """При вводе кода сбрасываем прежний предпросмотр и проверяем структуру
        в реальном времени (валидность GTIN и серии)."""
        code = self._clean_code_input(self._quick_code_get())
        self.quick_preview_canvas.delete("all")
        self._quick_image_ref = None
        if not code:
            self.quick_status_var.set("Вставьте код маркировки и нажмите «Проверить»")
            return
        try:
            from converter import validate_code_structure
            problems = validate_code_structure(code)
            short = self._is_short_code(code)
            if problems and not short:
                self.quick_status_var.set(
                    "⚠ Неверный код: " + "; ".join(problems) + " — нажмите «Проверить» для подробностей")
            else:
                self.quick_status_var.set("✓ Структура кода корректна. Нажмите «Проверить» для DataMatrix.")
        except Exception:
            self.quick_status_var.set("Вставьте код маркировки и нажмите «Проверить»")

    def _quick_clear(self) -> None:
        """Очищает поле ввода, статус и предпросмотр."""
        if hasattr(self, "quick_code_text"):
            self.quick_code_text.delete("1.0", "end")
        else:
            self.quick_code_var.set("")
        self.quick_status_var.set("Вставьте код маркировки и нажмите «Проверить»")
        self.quick_preview_canvas.delete("all")
        self._quick_image_ref = None

    def _quick_generate(self) -> None:
        """Проверяет введённый код и показывает DataMatrix 25×25 мм в 100% масштабе."""
        from converter import validate_code_structure, gs1data_to_zint_from_short, find_zint_exe
        code = self._clean_code_input(self._quick_code_get())
        if not code:
            self.quick_status_var.set("Пустой код. Вставьте код маркировки.")
            return
        problems = validate_code_structure(code)
        # Укороченный код (01+GTIN+21+серия без криптохвоста 91/92) — валиден:
        # это обычный формат кодов из CSV-этикеток, разделители GS тут не нужны.
        short = self._is_short_code(code)
        if problems and not short:
            self.quick_status_var.set("Код не прошёл проверку: " + "; ".join(problems))
        elif short:
            self.quick_status_var.set("Код корректен (укороченный). Генерирую DataMatrix…")
        else:
            self.quick_status_var.set("Код корректен. Генерирую DataMatrix…")
        self.root.update_idletasks()

        # строим DataMatrix из укороченного кода (01+GTIN+21+серия+91), потому что
        # именно так код считывается при проверке в «Честном знаке».
        try:
            zint_exe = find_zint_exe()
            if zint_exe is None:
                raise RuntimeError("Не найден zint.exe")
            zint_data = gs1data_to_zint_from_short(code)
            import subprocess
            import tempfile
            with tempfile.TemporaryDirectory() as td:
                png_path = Path(td) / "quick.png"
                # --scale=10 делает DataMatrix 25 мм при 100%, без сжатия вниз
                proc = subprocess.run(
                    [str(zint_exe), "-b", "DATAMATRIX", "--gs1", "--gssep",
                     "--square", "--scale=10", "-d", zint_data, "-o", str(png_path)],
                    capture_output=True, text=True, timeout=30,
                    creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
                )
                if proc.returncode != 0 or not png_path.exists():
                    raise RuntimeError("Ошибка генерации DataMatrix")
                from converter import add_dm_quiet_zone
                add_dm_quiet_zone(png_path, 10)
                from PIL import Image, ImageTk
                img = Image.open(str(png_path)).convert("RGBA")
                self._show_quick_image(img)
            self.quick_status_var.set(
                "Готово: DataMatrix 25×25 мм в полном размере. Наведите камеру телефона."
            )
        except Exception as exc:
            self.quick_status_var.set("Ошибка: " + str(exc))

    def _show_quick_image(self, img: object) -> None:
        """Отображает готовое изображение DataMatrix на канвасе в полном размере
        (без уменьшения), чтобы код было легко навести камерой."""
        from PIL import ImageTk
        photo = ImageTk.PhotoImage(img)
        self._quick_image_ref = photo  # держим ссылку, иначе фото исчезнет
        self.quick_preview_canvas.delete("all")
        self.quick_preview_canvas.create_image(0, 0, image=photo, anchor="nw")
        self.quick_preview_canvas.configure(scrollregion=(0, 0, img.width, img.height))

    def _toggle_tab(self, tab_text: str) -> None:
        """Открывает страницу по её имени (навигация из шапки/меню «Вид»)."""
        self._select_tab(tab_text)

    def _select_tab(self, tab_text: str) -> None:
        """Показывает страницу и поднимает её (переход из меню и кнопок).

        Скрываемую страницу снимаем с grid (grid_remove), а новую — возвращаем
        (grid). Все страницы изначально размещены в одной ячейке
        page_container (row=0, column=0), поэтому без tkraise() видимой
        остаётся последняя созданная страница (Журнал) — это выглядело как
        «на старте открывается журнал». tkraise() обязателен, но чтобы окно
        не «дёргалось», сначала снимаем старую страницу с grid (grid_remove),
        затем поднимаем новую — лишних <Configure> невидимым канвасам не
        рассылается.
        """
        if not hasattr(self, "pages"):
            return
        page = self.pages.get(tab_text)
        if page is None:
            return
        if getattr(self, "_current_page", None) == tab_text:
            return
        # Отключаем фоновые <Configure>-перерисовки на время замены страницы:
        # иначе десятки RoundedButton/_render-колбэков перерисовываются прямо
        # в момент переключения и окно «моргает». Обойдём один раз в конце.
        was_switching = getattr(self, "_switching_tab", False)
        self._switching_tab = True
        try:
            old = self.pages.get(getattr(self, "_current_page", None))
            if old is not None and old is not page:
                old.grid_remove()
            page.grid(row=0, column=0, sticky="nsew")
            # поднимаем новую страницу поверх остальных (все размещены в одной
            # ячейке); без этого видимой остаётся последняя созданная страница
            page.tkraise()
            self._current_page = tab_text
            self._refresh_nav_active()
            # даём Tk один раз пересчитать геометрию новым содержимым
            try:
                self.root.update_idletasks()
            except Exception:
                pass
            # Живые предпросмотры при скрытой странице пропускались — теперь
            # страница видна, догоняем их, чтобы канвас показал актуальное.
            if tab_text == "Этикетки DataMatrix":
                try:
                    self._update_live_mock()
                except Exception:
                    pass
            elif tab_text == "Этикетка":
                try:
                    self._schedule_et_preview(delay_ms=50)
                except Exception:
                    pass
        except Exception:
            pass
        finally:
            # сбрасываем флаг только если нами был установлен (вложенный
            # вызов _select_tab из предпросмотра должен сохранить флаг)
            self._switching_tab = was_switching

    def _setup_hotkeys(self) -> None:
        """Регистрирует горячие клавиши приложения.

        Ctrl+G — сгенерировать PDF, Ctrl+P — печать, Ctrl+E — экспорт PNG,
        Ctrl+R — проверка кодов. Не трогаем Ctrl+V/Ctrl+A/Ctrl+C (вставка/выделение).
        """
        if not hasattr(self, "root"):
            return
        try:
            self.root.bind("<Control-g>", lambda e: (self._generate_dm_pdf() or "break"))
        except Exception:
            pass
        try:
            self.root.bind("<Control-p>", lambda e: (self._print_dm_pdf() or "break"))
        except Exception:
            pass
        try:
            self.root.bind("<Control-e>", lambda e: (self._export_dm_png() or "break"))
        except Exception:
            pass
        try:
            self.root.bind("<Control-r>", lambda e: (self._check_dm_codes() or "break"))
        except Exception:
            pass

    def _setup_scanner(self) -> None:
        """Готовит приём сканера штрихкодов (клавиатурный режим).

        Сканер работает как обычная клавиатура: вводит код в активное поле и
        шлёт Enter. Чтобы сканер работал «в любом поле кода», слушаем Enter
        на корневом окне: если это не поле «Быстрый DataMatrix», то введённый
        в активное поле текст переносим туда и запускаем генерацию. Это делает
        работу сканера удобной из любой точки окна.
        """
        if not hasattr(self, "root"):
            return

        self._scanner_on_enter = self._make_scanner_enter_handler()
        self._apply_scanner_enabled()

    def _make_scanner_enter_handler(self):
        """Создаёт и возвращает обработчик Enter сканера (для вкл/выкл приёма)."""
        def _on_enter(event=None) -> None:
            # если активно поле быстрого DataMatrix — там Enter уже обрабатывается
            try:
                focus = self.root.focus_get()
                if focus is getattr(self, "quick_code_text", None):
                    self._quick_generate()
                    return "break"
            except Exception:
                pass
            # если активное поле имеет какой-то текст — переносим его во вкладку
            try:
                val = ""
                if focus is not None:
                    # Entry / Combobox: get() без аргументов
                    if hasattr(focus, "get"):
                        try:
                            candidate = focus.get()
                            if isinstance(candidate, str):
                                val = candidate.strip()
                        except Exception:
                            val = ""
                    # Text / ScrolledText: get("1.0","end-1c")
                    if not val and hasattr(focus, "get") and hasattr(focus, "delete"):
                        try:
                            val = str(focus.get("1.0", "end-1c")).strip()
                        except Exception:
                            val = ""
                if val and self._looks_like_code(val):
                    self._on_scanner_code(val)
                    return "break"
            except Exception:
                pass
            return None
        self._scanner_counter: int = 0
        return _on_enter

    def _apply_scanner_enabled(self) -> None:
        """Включает/выключает приём сканера по галочке в меню.

        В зависимости от выбранного режима:
          * keyboard — глобальный перехват Enter (сканер как клавиатура);
          * com — фоновый наблюдатель на COM-порту (сканер как Serial).
        """
        if not hasattr(self, "root"):
            return
        if not self.scanner_enabled.get():
            self._stop_com_listener()
            try:
                self.root.unbind("<Return>", self._scanner_on_enter)
            except Exception:
                pass
            return
        mode = getattr(self, "scanner_mode_var", None)
        if mode is not None and mode.get() == "com":
            self.root.unbind("<Return>", self._scanner_on_enter)
            self._start_com_listener()
        else:
            self._stop_com_listener()
            self.root.bind("<Return>", self._scanner_on_enter, add="+")

    def _start_com_listener(self) -> None:
        """Запускает фоновый наблюдатель на выбранном COM-порту."""
        import scanner as scanner_mod
        self._stop_com_listener()
        port = getattr(self, "scanner_port_var", None)
        if port is None or not port.get():
            return
        try:
            sc = scanner_mod.SerialScanner(port.get(), on_code=self._on_scanner_code,
                                           on_error=lambda m: self._scanner_com_error(m))
            err = sc.open()
            if err:
                self._scanner_com_error(err)
                return
            self._scanner_com = sc
        except Exception:
            self._scanner_com = None

    def _stop_com_listener(self) -> None:
        sc = getattr(self, "_scanner_com", None)
        if sc is not None:
            try:
                sc.close()
            except Exception:
                pass
        self._scanner_com = None

    def _scanner_com_error(self, message: str) -> None:
        self.root.after(0, lambda: self.status_var.set(message))
        self.root.after(0, lambda m=message: self._global_log(f"Сканер (COM): ошибка — {m}"))

    def _on_scanner_code(self, val: str) -> None:
        """Сканированный код: инкремент счётчика и перенос в Быстрый DataMatrix."""
        self._scanner_counter = getattr(self, "_scanner_counter", 0) + 1
        self._scanner_track_code(val)
        n = self._scanner_counter
        self.root.after(0, lambda n=n: self._global_log(
            f"Сканер: код #{n} считан ({len(val)} симв.)"))
        self._set_quick_code(val)
        self._select_tab("Быстрый DataMatrix")
        self._quick_generate()

    def _show_scanner_check(self) -> None:
        """Окно «Сканер: настройки и проверка».

        Показывает, какое оборудование Windows видит как сканер (COM-порты
        и USB/HID-устройства ввода), позволяет выбрать режим приёма
        (Клавиатура или конкретный COM-порт) и проверить его, а также
        содержит поле со счётчиком считанных кодов.
        """
        import scanner_devices
        import scanner as scanner_mod

        win = tk.Toplevel(self.root)
        self._add_dialog_logo(win)
        win.title("Сканер: настройки и проверка")
        win.resizable(False, False)
        win.transient(self.root)

        result_var = tk.StringVar(value="Наведите сканер на код…")
        counter_var = tk.StringVar(value="Считано кодов: 0")
        done = {"n": 0}
        status_var = tk.StringVar(value="")
        device_var = tk.StringVar(value="")
        com_evt = {"scanner": None}

        # ---------- обнаружение оборудования ----------
        hid_items = scanner_devices.list_hid_keyboards()
        com_items = scanner_devices.list_com_ports()

        tk.Label(win, text="Найденные сканеры:",
                 font=("Arial", 10, "bold")).pack(anchor="w", padx=16, pady=(12, 2))
        tk.Label(win, text="Выберите устройство, которым пользуетесь. "
                           "Мыши, клавиатуры и другая периферия не показываются.",
                 wraplength=440, justify="left", fg="#666"
                 ).pack(anchor="w", padx=16)

        # модель выбора устройства: (метка, ключ)
        device_list = ttk.Treeview(win, columns=("type",), show="tree",
                                   height=5, selectmode="browse")
        device_list.heading("#0", text="Устройство")
        device_list.column("#0", width=420)
        device_list.column("type", width=10, stretch=False)
        device_list.pack(padx=16, pady=(6, 2), fill="x")

        def _collect_devices() -> list[tuple[str, str, str]]:
            """Возвращает [(метка, тип)], где тип 'keyboard' или 'com:ПОРТ'."""
            items = []
            for p in com_items:
                label = f"{p.name or p.device}  [{p.device}]"
                items.append((label, f"com:{p.device}"))
            for h in hid_items:
                mark = "  (сканер)" if scanner_devices.is_likely_scanner_vid(h.vid) else ""
                label = f"{h.name}  (VID:{h.vid} PID:{h.pid}){mark}"
                items.append((label, "keyboard"))
            return items

        def _refresh_devs() -> None:
            nonlocal hid_items, com_items
            hid_items = scanner_devices.list_hid_keyboards()
            com_items = scanner_devices.list_com_ports()
            device_list.delete(*device_list.get_children())
            for label, key in _collect_devices():
                device_list.insert("", "end", iid=key, text=label,
                                   values=("usb",))
            # если выбранное устройство пропало (отключено) — сбрасываем
            if device_var.get():
                has = device_var.get() in {k for _l, k in _collect_devices()}
                if not has:
                    device_var.set("")
            if not device_list.get_children():
                status_var.set(
                    "Сканер не обнаружен. Подключите его по USB и нажмите «Обновить».")
            else:
                status_var.set("Найдено устройств: "
                               + str(len(device_list.get_children())))
                # предвыбор первого
                if not device_var.get():
                    first = device_list.get_children()[0]
                    device_list.selection_set(first)
                    device_var.set(first)

        def _on_select(_event=None) -> None:
            sel = device_list.selection()
            if sel:
                device_var.set(sel[0])

        device_list.bind("<<TreeviewSelect>>", _on_select)

        _refresh_devs()

        ttk.Label(win, textvariable=status_var, foreground="#a33",
                  wraplength=440, justify="left"
                  ).pack(anchor="w", padx=16, pady=(4, 0))

        # ---------- тест ----------
        sep = ttk.Separator(win, orient="horizontal")
        sep.pack(fill="x", padx=16, pady=(10, 6))
        ttk.Label(win, text="Проверка приёма:",
                  font=("Arial", 10, "bold")).pack(anchor="w", padx=16,
                                                   pady=(0, 4))

        ttk.Label(win, text="Клавиатурный режим: наведите сканер — код "
                            "появится ниже. COM-режим: откройте наблюдатель "
                            "и наведите сканер.",
                  wraplength=430, justify="left").pack(anchor="w", padx=16)

        entry = ttk.Entry(win, width=50)
        entry.pack(padx=16, pady=(6, 0))

        def _apply_code(code: str) -> bool:
            if not code or not self._looks_like_code(code):
                return False
            done["n"] += 1
            counter_var.set(f"Считано кодов: {done['n']}")
            result_var.set(f"Принято: {self._short_code(code)}")
            entry.delete(0, "end")
            return True

        def _on_local_enter(event=None) -> None:
            widget = self.root.focus_get()
            if widget is not entry:
                return None
            code = entry.get()
            if _apply_code(code):
                return "break"
            return None

        entry.bind("<Return>", _on_local_enter)

        # возвращает выбранное устройство: ("keyboard", "") или ("com", "COM3")
        def _selected_device() -> tuple[str, str]:
            key = device_var.get()
            if key.startswith("com:"):
                return ("com", key.split(":", 1)[1])
            return ("keyboard", "")

        # наблюдатель COM для теста (только если выбрано COM-устройство)
        def _start_watch() -> None:
            sc = com_evt.get("scanner")
            if sc is not None:
                try:
                    sc.close()
                except Exception:
                    pass
                com_evt["scanner"] = None
            mode, port = _selected_device()
            if mode != "com" or not port:
                status_var.set("Выберите COM-устройство из списка сканеров, "
                               "чтобы проверить порт.")
                return
            status_var.set(f"Открываю {port}…")

            def _on_code(code: str) -> None:
                # вызов из фонового потока — планируем в GUI
                self.root.after(0, lambda: _apply_code(code))

            def _on_err(msg: str) -> None:
                self.root.after(0, lambda: status_var.set(msg))

            sc = scanner_mod.SerialScanner(port, on_code=_on_code,
                                           on_error=_on_err)
            err = sc.open()
            if err:
                status_var.set(err)
                sc.close()
                return
            com_evt["scanner"] = sc
            status_var.set(f"Наблюдатель {port} открыт. Наведите сканер.")

        def _stop_watch() -> None:
            sc = com_evt.get("scanner")
            if sc is not None:
                try:
                    sc.close()
                except Exception:
                    pass
                com_evt["scanner"] = None
                status_var.set("Наблюдатель остановлен.")

        # ---------- возврат выбора в основное окно ----------
        def _apply_settings() -> None:
            mode, port = _selected_device()
            if not device_var.get():
                messagebox.showwarning("Сканер", "Не выбрано ни одно устройство.")
                return
            self.scanner_mode_var.set(mode)
            self.scanner_port_var.set(port)
            self._apply_scanner_enabled()
            if mode == "com":
                messagebox.showinfo("Сканер", f"Использую COM-порт {port}.")
            else:
                messagebox.showinfo("Сканер",
                                    "Использую сканер как клавиатуру (USB HID).")

        ttk.Label(win, textvariable=result_var, wraplength=430, justify="left"
                  ).pack(anchor="w", padx=16, pady=(4, 0))
        ttk.Label(win, textvariable=counter_var, foreground="#1a7f37"
                  ).pack(anchor="w", padx=16, pady=(2, 6))

        btn_row = ttk.Frame(win)
        btn_row.pack(pady=(4, 12))
        self._rbtn(btn_row, text="Обновить", command=_refresh_devs,
                   style="Neutral", padding=(10, 5)
                   ).pack(side="left", padx=4)
        self._rbtn(btn_row, text="Слушать COM", command=_start_watch,
                   style="Info", padding=(10, 5)).pack(side="left", padx=4)
        self._rbtn(btn_row, text="Остановить", command=_stop_watch,
                   style="Danger", padding=(10, 5)).pack(side="left", padx=4)
        self._rbtn(btn_row, text="Применить", command=_apply_settings,
                   style="Accent", padding=(10, 5)).pack(side="left", padx=4)
        self._rbtn(btn_row, text="Закрыть", command=win.destroy,
                   style="Neutral", padding=(10, 5)).pack(side="left", padx=4)

        def _on_close() -> None:
            _stop_watch()
            win.destroy()

        win.protocol("WM_DELETE_WINDOW", _on_close)
        self._theme_dialog(win)
        entry.focus_set()

    def _render_code128_png(self, text: str, scale: int = 8) -> str | None:
        """Генерирует обычный Code128-штрихкод (не GS1) через zint и
        возвращает путь к PNG. text — строка, которую кодируем (например
        служебный код MERTECH '090400'). Возвращает None при ошибке."""
        from converter import find_zint_exe
        import subprocess, tempfile
        from pathlib import Path
        zint = find_zint_exe()
        if zint is None:
            return None
        td = tempfile.mkdtemp(prefix="dctools_bc_")
        png = str(Path(td) / "code.png")
        try:
            proc = subprocess.run(
                [str(zint), "-b", "CODE128", "--scale", str(scale),
                 "-d", text, "-o", png],
                capture_output=True, text=True, timeout=20,
                creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
            if proc.returncode != 0 or not Path(png).is_file():
                return None
            return png
        except Exception:
            return None

    def _show_scanner_barcodes(self) -> None:
        """Окно со служебными штрихкодами MERTECH.

        Для сканеров MERTECH, подключённых как COM-порт, бывает нужно
        перевести сканер в режим USB-COM служебным штрихкодом. Здесь эти
        штрихкоды показаны на экране — сканер просто наводится на нужный
        код, как на бумажный.
        """
        from PIL import Image, ImageTk
        win = tk.Toplevel(self.root)
        self._add_dialog_logo(win)
        win.title("Служебные штрихкоды MERTECH")
        win.resizable(False, False)
        win.transient(self.root)

        codes = [
            ("090400", "Перевести сканер в режим USB-COM",
             "Отсканируйте этот штрихкод сканером. После этого сканер "
             "будет передавать данные в COM-порт."),
            ("080404", "Очистить префиксы и суффиксы",
             "Отсканируйте также — чтобы сканер не добавлял к коду "
             "лишних символов."),
        ]

        tk.Label(win, text="Наведите сканер на нужный штрихкод, как на "
                           "бумажку.",
                 wraplength=480, justify="left", font=("Arial", 10)
                 ).pack(padx=16, pady=(12, 2))

        _refs = []
        _tmp_dirs: list[Path] = []

        for value, title, note in codes:
            png = self._render_code128_png(value)
            if png:
                _tmp_dirs.append(Path(png).parent)
            row = ttk.Frame(win)
            row.pack(fill="x", padx=16, pady=4)
            ttk.Label(row, text=title, font=("Arial", 10, "bold")
                      ).pack(anchor="w")
            if png:
                img = Image.open(png).convert("RGBA")
                photo = ImageTk.PhotoImage(img)
                _refs.append(photo)  # держим ссылку
                tk.Label(row, image=photo, bg="white"
                         ).pack(anchor="w", pady=2)
            ttk.Label(row, text=note + f"\nКод: {value}",
                      wraplength=480, justify="left", fg="#555"
                      ).pack(anchor="w")

        def _close_barcodes() -> None:
            # удаляем временные папки со штрихкодами, чтобы не копить мусор
            import shutil
            for d in _tmp_dirs:
                try:
                    shutil.rmtree(d, ignore_errors=True)
                except Exception:
                    pass
            win.destroy()

        self._rbtn(win, text="Закрыть", command=_close_barcodes,
                   style="Neutral", padding=(12, 6)).pack(pady=(8, 12))
        win.protocol("WM_DELETE_WINDOW", _close_barcodes)
        self._theme_dialog(win)

    def _show_scanner_diag(self) -> None:
        """Окно «Журнал диагностики сканера».

        Собирает автоматический отчёт о том, что Windows видит как
        устройства ввода и последовательные порты, а также логирует
        нажатия клавиш и байты с COM-порта в реальном времени.
        Журнал можно скопировать и переслать для разбора — в том числе
        «с другого компьютера», где подключён сканер.
        """
        import scanner_diag
        import scanner as scanner_mod

        win = tk.Toplevel(self.root)
        self._add_dialog_logo(win)
        win.title("Журнал диагностики сканера")
        win.geometry("640x520")
        win.transient(self.root)

        log_text = scrolledtext.ScrolledText(
            win, wrap="none", font=("Consolas", 9), state="disabled")
        log_text.pack(fill="both", expand=True, padx=8, pady=(8, 4))

        def _append(line: str) -> None:
            log_text.configure(state="normal")
            log_text.insert("end", line + "\n")
            log_text.see("end")
            log_text.configure(state="disabled")

        # заголовок и начало журнала
        import time as _time
        _append("Содержание:")
        _append("  1) отчёт об оборудовании (COm/HID/USB с VID:PID);\n"
                "  2) живые события: нажатия клавиш и Enter от сканера;\n"
                "  3) если открыт COM-порт — принятые байты.")
        _append("")

        # строка-подсказка что делать
        hint = "Наведите сканер на код теперь — и нажмите Enter. "
        hint += "Байты/нажатия появятся в журнале."
        _append(">>> ПРОВЕРКА: " + hint)

        # --- живой захват нажатий (клавиатурный сканер) ---
        def _on_key(event=None) -> None:
            try:
                wname = event.widget.winfo_class() if event.widget else "?"
            except Exception:
                wname = "?"
            kc = getattr(event, "keysym", "?")
            # если это Enter/Return — особое сообщение
            if kc in ("Return", "KP_Enter"):
                _append(f"[клавиша] Enter нажата в поле {wname}")
            else:
                _append(f"[клавиша] {kc}")
        win.bind("<Key>", _on_key, add="+")

        # --- COM-наблюдатель (если выбран COM) ---
        diag_scanner = {"s": None}
        port = getattr(self, "scanner_port_var", None)
        if port and port.get():
            def _com_code(code: str) -> None:
                self.root.after(0, lambda: _append(f"[COM] код: {code}"))
            def _com_err(msg: str) -> None:
                self.root.after(0, lambda: _append(f"[COM] ошибка: {msg}"))
            try:
                sc = scanner_mod.SerialScanner(port.get(),
                                               on_code=_com_code,
                                               on_error=_com_err)
                err = sc.open()
                if err:
                    _append(f"[COM] {err}")
                else:
                    _append(f"[COM] слушаю {port.get()}…")
                    diag_scanner["s"] = sc
            except Exception as exc:
                _append(f"[COM] не удалось открыть: {exc}")

        # --- кнопка сбора отчёта об оборудовании ---
        def _collect_report() -> None:
            _append("")
            _append(">>> Отчёт об оборудовании…")
            report = scanner_diag.collect_diagnostic()
            for line in report.splitlines():
                _append(line)

        _append("")
        _append(">>> Нажмите «Собрать отчёт об оборудовании» ниже, а также")
        _append("    наведите сканер на такой код и посмотрите, что появится.")
        _append("")

        buttons = ttk.Frame(win)
        buttons.pack(fill="x", padx=8, pady=(0, 8))

        def _copy_all() -> None:
            txt = log_text.get("1.0", "end-1c")
            win.clipboard_clear()
            win.clipboard_append(txt)
            _append("[+] Журнал скопирован в буфер обмена")

        self._rbtn(buttons, text="Собрать отчёт об оборудовании",
                   command=_collect_report,
                   style="Info", padding=(10, 5)).pack(side="left", padx=3)
        self._rbtn(buttons, text="Копировать журнал",
                   command=_copy_all,
                   style="Neutral", padding=(10, 5)).pack(side="left", padx=3)
        self._rbtn(buttons, text="Закрыть", command=win.destroy,
                   style="Neutral", padding=(10, 5)).pack(side="left", padx=3)
        self._theme_dialog(win)

        def _on_close() -> None:
            sc = diag_scanner.get("s")
            if sc is not None:
                try:
                    sc.close()
                except Exception:
                    pass
            win.destroy()
        win.protocol("WM_DELETE_WINDOW", _on_close)

    @staticmethod
    def _short_code(code: str) -> str:
        """Укорачивает код для показа, если он длинный."""
        return code if len(code) <= 40 else code[:37] + "…"

    @staticmethod
    def _looks_like_code(val: str) -> bool:
        """Эвристика: похож ли текст на код маркировки (длинная строка без
        пробелов, только цифры и допустимые символы GS-датаматрикса)."""
        if len(val) < 14:
            return False
        if any(ch.isspace() for ch in val):
            return False
        # допустимые символы: цифры, латиница, скобки (AI), разделитель GS, дефис
        allowed = set(
            "0123456789" + "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz"
            + "()\x1d-#%&/.*"
        )
        return all(ch in allowed for ch in val)

    def _set_quick_code(self, code: str) -> None:
        """Кладёт код в поле «Быстрый DataMatrix» и открывает эту страницу."""
        if not hasattr(self, "quick_code_text"):
            return
        self.quick_code_text.delete("1.0", "end")
        self.quick_code_text.insert("1.0", code)
        self._select_tab("Быстрый DataMatrix")

    def _setup_tab_drag(self) -> None:
        """Больше не нужно: вкладки заменены страницами с навигацией в шапке."""
        return

    def _preview_canvas_width(self) -> int:
        """Считывает ширину канваса полного предпросмотра В ГЛАВНОМ потоке
        (из фонового потока обращаться к Tcl нельзя). Возвращает реальную
        ширину или разумное значение по умолчанию."""
        try:
            if self.dm_full_preview_canvas.winfo_exists():
                self.root.update_idletasks()
                w = self.dm_full_preview_canvas.winfo_width()
                if w > 100:
                    return w
        except Exception:
            pass
        return 300

    def _preview_params(self) -> dict:
        """Собирает ВСЕ значения настроек этикетки в главном потоке, чтобы
        фоновый поток предпросмотра не обращался к Tk-переменным."""
        try:
            size_w, size_h = self._parse_label_size(self.dm_label_size_var.get())
        except ValueError:
            size_w, size_h = 58, 40
        return {
            "size_w": size_w,
            "size_h": size_h,
            "production_date": self.dm_date_var.get().strip(),
            "expiry": self.dm_expiry_var.get().strip(),
            "batch": self.dm_batch_var.get().strip(),
            "name": self.dm_name_var.get().strip(),
            "show_date": bool(self.dm_show_date_var.get()),
            "show_expiry": bool(self.dm_show_expiry_var.get()),
            "show_batch": bool(self.dm_show_batch_var.get()),
            "show_code": bool(self.dm_show_code_var.get()),
            "use_short": bool(self.dm_show_short_var.get()),
            "code_pos": self._code_pos_value(),
            "bold_name": bool(self.dm_bold_name_var.get()),
            "bold_date": bool(self.dm_bold_date_var.get()),
            "bold_expiry": bool(self.dm_bold_expiry_var.get()),
            "bold_batch": bool(self.dm_bold_batch_var.get()),
            "bold_code": bool(self.dm_bold_code_var.get()),
            "size_name": _float_or_none(self.dm_size_name_var.get()),
            "size_date": _float_or_none(self.dm_size_date_var.get()),
            "size_expiry": _float_or_none(self.dm_size_expiry_var.get()),
            "size_batch": _float_or_none(self.dm_size_batch_var.get()),
            "size_code": _float_or_none(self.dm_size_code_var.get()),
        }

    def _preview_dm(self) -> None:
        files = getattr(self, "_dm_csv_files", None) or []
        if not files:
            single = self.dm_csv_var.get().strip()
            if single:
                files = [Path(single)]
        if not files:
            messagebox.showerror("Ошибка", "Сначала выберите CSV-файл(ы)")
            return
        missing = [str(f) for f in files if not f.is_file()]
        if missing:
            messagebox.showerror("Ошибка", f"CSV-файл не найден:\n" + "\n".join(missing))
            return

        self.dm_status_var.set("Генерация предпросмотра...")

        # защита от одновременного запуска нескольких потоков (гонка):
        # если предпросмотр уже генерируется — не запускаем новый
        if getattr(self, "_preview_busy", False):
            return
        self._preview_busy = True

        # собираем настройки и ширину канваса ДО запуска фонового потока
        display_width = self._preview_canvas_width()
        params = self._preview_params()

        def work() -> None:
            try:
                csv_text = self._collect_dm_csv_text()
                combined, total = self._build_preview_images(
                    csv_text, max_codes=30, display_width=display_width, params=params
                )
                # отрисовка выполняется в главном потоке через очередь событий
                # (из фонового потока нельзя трогать Tk или вызывать root.after)
                self.events.put(("preview_draw", (combined, total)))
            except Exception as exc:
                self.events.put(("preview_error", str(exc)))

        threading.Thread(target=work, daemon=True).start()

    def _open_full_preview(self) -> None:
        """Открывает предпросмотр в отдельном модальном окне (Toplevel).
        Окно переиспользуется одним — если уже открыто, просто показываем его."""
        if getattr(self, "_preview_win", None) is not None and self._preview_win.winfo_exists():
            self._preview_win.deiconify()
            self._preview_win.lift()
            self._preview_win.focus_force()
            self._render_full_preview()
            return

        win = tk.Toplevel(self.root)
        self._add_dialog_logo(win)
        win.title("Предпросмотр этикеток")
        win.transient(self.root)          # модальное поверх основного окна
        win.geometry("520x700")
        win.minsize(360, 480)
        win.protocol("WM_DELETE_WINDOW", lambda: self._close_preview())

        win.columnconfigure(0, weight=1)
        win.rowconfigure(1, weight=1)

        ttk.Label(
            win, text="Предпросмотр (до 30 этикеток). Нажмите «Обновить» "
                      "или измените настройки — перестроится по текущим параметрам."
        ).grid(row=0, column=0, sticky="w", padx=10, pady=(8, 4))

        # канвас предпросмотра в модальном окне
        self.dm_full_preview_canvas = tk.Canvas(
            win, bg="#ffffff", highlightthickness=0, yscrollcommand=None
        )
        self.dm_full_preview_canvas.grid(row=1, column=0, sticky="nsew", padx=(10, 0))
        self.dm_full_preview_scrollbar = ttk.Scrollbar(
            win, orient="vertical", command=self.dm_full_preview_canvas.yview
        )
        self.dm_full_preview_scrollbar.grid(row=1, column=1, sticky="ns", pady=(0, 0))
        self.dm_full_preview_canvas.configure(
            yscrollcommand=self.dm_full_preview_scrollbar.set
        )

        def _on_fullwheel(event) -> None:
            if self.dm_full_preview_canvas.winfo_exists():
                self.dm_full_preview_canvas.yview_scroll(
                    int(-1 * (event.delta / 120)), "units"
                )

        self.dm_full_preview_canvas.bind(
            "<Enter>", lambda _e: self.dm_full_preview_canvas.bind_all(
                "<MouseWheel>", _on_fullwheel)
        )
        self.dm_full_preview_canvas.bind(
            "<Leave>", lambda _e: self.dm_full_preview_canvas.unbind_all("<MouseWheel>")
        )

        btn_row = ttk.Frame(win)
        btn_row.grid(row=2, column=0, columnspan=2, sticky="ew", padx=10, pady=8)
        RoundedButton(
            btn_row, text="Обновить предпросмотр",
            command=lambda: self._render_full_preview(),
            style="Info", padding=(12, 6),
            icon=ACTION_ICONS["refresh"]).pack(side="left")
        RoundedButton(
            btn_row, text="Закрыть", command=lambda: self._close_preview(),
            style="Neutral", padding=(12, 6),
            icon=ACTION_ICONS["close"]).pack(side="right")

        self._preview_win = win
        win.update_idletasks()
        _center_window_over(win, self.root)
        self._render_full_preview()

    def _close_preview(self) -> None:
        """Закрывает модальное окно предпросмотра и освобождает ресурсы."""
        win = getattr(self, "_preview_win", None)
        if win is not None and win.winfo_exists():
            win.destroy()
        self._preview_win = None
        # сбрасываем изображение, чтобы не держать память
        self._dm_preview_images = []

    def _render_full_preview(self) -> None:
        """Запускает полный предпросмотр всех этикеток (в фоновом потоке).
        Результат рисуется в канвас модального окна `_preview_win`."""
        files = getattr(self, "_dm_csv_files", None) or []
        if not files:
            single = self.dm_csv_var.get().strip()
            if single:
                files = [Path(single)]
        if not files:
            messagebox.showerror("Ошибка", "Сначала выберите CSV-файл(ы)")
            return
        # если модальное окно закрыто — ничего не рисуем
        win = getattr(self, "_preview_win", None)
        if win is None or not win.winfo_exists():
            return
        self.dm_status_var.set("Генерация предпросмотра...")
        if getattr(self, "_preview_busy", False):
            return
        self._preview_busy = True

        # собираем настройки и ширину канваса ДО запуска фонового потока
        display_width = self._preview_canvas_width()
        params = self._preview_params()

        def work() -> None:
            try:
                csv_text = self._collect_dm_csv_text()
                combined, total = self._build_preview_images(
                    csv_text, max_codes=30, display_width=display_width, params=params
                )
                self.events.put(("preview_draw", (combined, total)))
            except Exception as exc:
                self.events.put(("preview_error", str(exc)))

        threading.Thread(target=work, daemon=True).start()

    def _label_pdf_kwargs(self, params: dict) -> dict:
        """Общие параметры генератора: предпросмотр и живой макет должны
        собираться ровно так же, как печать."""
        return dict(
            heading=params.get("name", ""),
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
            bold_name=bool(params.get("bold_name", False)),
            bold_date=bool(params.get("bold_date", False)),
            bold_expiry=bool(params.get("bold_expiry", False)),
            bold_batch=bool(params.get("bold_batch", False)),
            bold_code=bool(params.get("bold_code", False)),
            size_name=params.get("size_name"),
            size_date=params.get("size_date"),
            size_expiry=params.get("size_expiry"),
            size_batch=params.get("size_batch"),
            size_code=params.get("size_code"),
        )

    def _build_single_label_image(
        self, csv_text: str, *, display_width: int, params: dict
    ):
        """Рендерит одну этикетку из настоящего PDF в картинку для канваса."""
        import tempfile

        import pymupdf
        from PIL import Image
        from converter import generate_label_pdf, parse_csv_codes

        codes = parse_csv_codes(csv_text)
        if not codes:
            raise RuntimeError("В выбранных файлах нет кодов")
        with tempfile.TemporaryDirectory() as td:
            tmp_pdf = Path(td) / "live.pdf"
            pages, err, saved = generate_label_pdf(
                codes[0],
                tmp_pdf,
                label_w_mm=params["size_w"],
                label_h_mm=params["size_h"],
                **self._label_pdf_kwargs(params),
            )
            if pages == 0 or saved is None:
                raise RuntimeError(err or "Не удалось построить макет")
            with pymupdf.open(str(saved)) as doc:
                page = doc[0]
                zoom = display_width / page.rect.width
                pix = page.get_pixmap(matrix=pymupdf.Matrix(zoom, zoom), alpha=False)
                return Image.frombytes("RGB", (pix.width, pix.height), pix.samples)

    def _build_preview_images(
        self,
        csv_text: str,
        *,
        max_codes: int,
        display_width: int,
        params: dict,
    ) -> tuple[object, int]:
        """Готовит предпросмотр из настоящего PDF-генератора, поэтому он
        совпадает с печатью 1:1 — включая переносы строк и расположение кода."""
        import tempfile

        import pymupdf
        from PIL import Image
        from converter import generate_label_pdf, parse_csv_codes

        codes = parse_csv_codes(csv_text)[:max_codes]
        if not codes:
            raise RuntimeError("В выбранных файлах нет кодов")

        size_w = params["size_w"]
        size_h = params["size_h"]
        canvas_w = display_width if display_width >= 100 else 300
        disp_w = max(min(340, canvas_w - 24), 80)

        with tempfile.TemporaryDirectory() as td:
            tmp_pdf = Path(td) / "preview.pdf"
            pages, err, saved = generate_label_pdf(
                "\n".join(codes),
                tmp_pdf,
                label_w_mm=size_w,
                label_h_mm=size_h,
                **self._label_pdf_kwargs(params),
            )
            if pages == 0 or saved is None:
                raise RuntimeError(err or "Не удалось построить предпросмотр")

            labels: list[Image.Image] = []
            with pymupdf.open(str(saved)) as doc:
                for page in doc:
                    zoom = disp_w / page.rect.width
                    pix = page.get_pixmap(matrix=pymupdf.Matrix(zoom, zoom), alpha=False)
                    labels.append(Image.frombytes("RGB", (pix.width, pix.height), pix.samples))

        if not labels:
            return Image.new("RGB", (400, 100), "white"), 0
        gap = 8
        combined_h = sum(label.height for label in labels) + gap * len(labels) + 14
        combined = Image.new(
            "RGB", (max(label.width for label in labels) + 40, combined_h), "#f0f0f0"
        )
        y_off = 14
        for label in labels:
            combined.paste(label, (20, y_off))
            y_off += label.height + gap
        return combined, len(labels)

    def _draw_preview(self, combined: object, code_count: int) -> None:
        """Отрисовывает готовое комбинированное изображение этикеток одним
        кадром (главный поток). Устраняет мерцание канваса."""
        from PIL import ImageTk

        cv = self.dm_full_preview_canvas
        try:
            exists = cv.winfo_exists()
        except Exception:
            exists = False
        if not exists:
            # окно предпросмотра закрыли — канвас уничтожен, не рисуем
            self._preview_busy = False
            return
        cv.delete("all")
        cv.update_idletasks()  # убеждаемся, что канвас очищен до нового рисунка
        if combined is None:
            canvas_w = cv.winfo_width() or 300
            cv.configure(scrollregion=(0, 0, canvas_w, 100))
            self.dm_status_var.set(f"Показано этикеток: {code_count}")
            return
        photo = ImageTk.PhotoImage(combined)
        if not hasattr(self, "_dm_preview_images"):
            self._dm_preview_images = []
        self._dm_preview_images = [photo]
        cv.create_image(0, 0, image=photo, anchor="nw")
        canvas_w = cv.winfo_width() or 300
        total_h = combined.height + 20
        cv.configure(scrollregion=(0, 0, max(canvas_w, combined.width), total_h))
        self.dm_status_var.set(f"Показано этикеток: {code_count}")

    def _sizes_for_group(self, group: str) -> list[str]:
        """Доступные размеры этикеток в зависимости от выбранной группы."""
        return sizes_for_group(group)

    def _on_show_change(self, _event=None) -> None:
        """При изменении галочек «что показывать» обновляет живой макет."""
        self._update_live_mock()

    def _update_live_mock(self) -> None:
        """Планирует перерисовку живого макета из настоящего PDF.

        Макет собирается тем же генератором, что и печать, поэтому переносы
        строк, размеры шрифтов и положение кода видны сразу. Перерисовка с
        задержкой — чтобы не запускать zint на каждое нажатие клавиши."""
        if getattr(self, "_live_render_after_id", None):
            try:
                self.root.after_cancel(self._live_render_after_id)
            except Exception:
                pass
        self._live_render_after_id = self.root.after(250, self._render_live_preview)

    def _render_live_preview(self) -> None:
        """Строит одну этикетку из настоящего PDF и рисует её на канвасе."""
        canvas = getattr(self, "dm_live_canvas", None)
        if canvas is None:
            return
        try:
            if not canvas.winfo_exists():
                return
        except Exception:
            return
        # страница скрыта — канвас не виден, перерисовка ни к чему и выглядит
        # как «пересборка» при переключении вкладок
        try:
            if not self._page_is_visible("Этикетки DataMatrix"):
                return
        except Exception:
            return

        width = canvas.winfo_width() or 300
        height = canvas.winfo_height() or 340
        try:
            size_w, size_h = self._parse_label_size(self.dm_label_size_var.get())
        except ValueError:
            size_w, size_h = 25, 25
        disp_w = max(min(width - 40, (height - 40) * size_w / size_h), 40)

        code = self._first_csv_code()
        if not code:
            lbl_w = disp_w
            lbl_h = lbl_w * size_h / size_w
            x0 = (width - lbl_w) / 2
            y0 = (height - lbl_h) / 2
            canvas.delete("all")
            canvas.create_rectangle(
                x0, y0, x0 + lbl_w, y0 + lbl_h,
                outline="#555555", width=2, fill="#ffffff",
            )
            canvas.create_text(
                width / 2, height / 2, text="Загрузите файл",
                fill="#999999", font=("Arial", 10),
            )
            return

        params = self._preview_params()

        def work() -> None:
            try:
                image = self._build_single_label_image(
                    code, display_width=int(disp_w), params=params
                )
                self.events.put(("live_preview", image))
            except Exception:
                self.events.put(("live_preview", None))

        threading.Thread(target=work, daemon=True).start()

    def _draw_live_image(self, image) -> None:
        """Рисует готовую картинку этикетки на канвасе живого макета."""
        from PIL import ImageTk

        canvas = getattr(self, "dm_live_canvas", None)
        if canvas is None:
            return
        try:
            if not canvas.winfo_exists():
                return
        except Exception:
            return
        if image is None:
            return
        width = canvas.winfo_width() or 300
        height = canvas.winfo_height() or 340
        self._live_photo = ImageTk.PhotoImage(image)
        canvas.delete("all")
        canvas.create_image(
            max((width - image.width) / 2, 0),
            max((height - image.height) / 2, 0),
            image=self._live_photo,
            anchor="nw",
        )

    def _insert_real_dm_async(self, code: str, x, y, size: int, use_short: bool = False) -> None:
        """Генерирует настоящий GS1 DataMatrix через zint в фоновом потоке
        (без окон) и вставляет картинку в макет по готовности.
        Только генерация PNG и resize выполняются в потоке; всё остальное,
        что связано с Tk (создание PhotoImage, отрисовка на канвасе), — в
        главном потоке через очередь событий."""
        canvas = getattr(self, "dm_live_canvas", None)
        if canvas is None:
            return

        def work() -> None:
            try:
                import subprocess
                import tempfile
                from pathlib import Path
                from converter import (
                    find_zint_exe, gs1data_to_zint_data,
                    code_identification, gs1data_to_zint_from_short,
                )
                from PIL import Image

                zint_exe = find_zint_exe()
                if zint_exe is None:
                    return
                if use_short:
                    data = gs1data_to_zint_from_short(code_identification(code))
                else:
                    data = gs1data_to_zint_data(code)
                with tempfile.TemporaryDirectory() as td:
                    png_path = Path(td) / "dm.png"
                    proc = subprocess.run(
                        [str(zint_exe), "-b", "DATAMATRIX", "--gs1", "--gssep",
                         "--square", f"--scale=8", "-d", data, "-o", str(png_path)],
                        capture_output=True, text=True, timeout=30,
                        creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
                    )
                    if proc.returncode != 0 or not png_path.exists():
                        return
                    from converter import add_dm_quiet_zone
                    add_dm_quiet_zone(png_path, 8)
                    img = Image.open(str(png_path)).convert("RGB")
                    img = img.resize((size, size), Image.LANCZOS)
                    # отдаём PIL-изображение в главный поток для отрисовки
                    self.events.put(("dm_live_insert", (img, x, y)))
            except Exception:
                pass

        threading.Thread(target=work, daemon=True).start()

    def _gs_char(self) -> str:
        return "\x1d"

    def _first_csv_code(self) -> str:
        """Возвращает первый реальный код из выбранных CSV/PDF-файлов (если есть).
        Использует кеш, вычисленный при выборе файлов, чтобы не перечитывать
        большой файл при каждом обновлении живого макета."""
        cached = getattr(self, "_dm_cached_first_code", None)
        if cached is not None:
            return cached
        try:
            from converter import parse_csv_codes
            text = self._collect_dm_csv_text()
            codes = parse_csv_codes(text)
            self._dm_cached_first_code = codes[0] if codes else None
            return self._dm_cached_first_code or ""
        except Exception:
            return ""

    @staticmethod
    def _draw_dm_mock(canvas, x, y, nx, ny, cell) -> None:
        """Рисует прямоугольную сетку точек (схема DataMatrix)."""
        import random
        random.seed(42)
        for ix in range(nx):
            for iy in range(ny):
                fill = "#000000" if (ix + iy * 7) % 3 == 0 else "#ffffff"
                canvas.create_rectangle(
                    x + ix * cell, y + iy * cell,
                    x + (ix + 1) * cell, y + (iy + 1) * cell,
                    fill=fill, outline=fill,
                )

    def _on_preview_input_change(self, _event=None) -> None:
        """При изменении размера/даты/партии/наименования обновляет живой
        макет этикетки (мгновенно, без тяжёлой генерации zint)."""
        self._update_live_mock()

    def _format_date_input(self, text: str, date_format: str) -> str:
        """Приводит введённый текст к маске выбранного формата:
        расставляет точки по позициям. Допускает неполный ввод
        (точки ставятся только на заполненные позиции)."""
        digits = "".join(ch for ch in text if ch.isdigit())
        if date_format in ("ММ.ГГГГ", "ММ.ГГ"):
            digits = digits[:6] if date_format == "ММ.ГГГГ" else digits[:4]
            dots = (1,)
        elif date_format == "ДД.ММ.ГГ":
            digits = digits[:6]
            dots = (1, 3)
        else:  # ДД.ММ.ГГГГ
            digits = digits[:8]
            dots = (1, 3)
        formatted = ""
        for i, ch in enumerate(digits):
            formatted += ch
            if i in dots and i + 1 < len(digits):
                formatted += "."
        return formatted

    def _on_date_format(self, event=None) -> None:
        """Обрабатывает ввод в полях даты производства и срока годности:
        расставляет точки по маске выбранного формата, подсвечивает поле
        по валидности и обновляет живой макет этикетки."""
        if event is not None:
            widget = getattr(event, "widget", None)
            if widget == self.dm_expiry_entry:
                fmt = self.dm_expiry_format_var.get()
            elif widget == self.dm_expiry_fmt_combo:
                fmt = self.dm_expiry_format_var.get()
                widget = self.dm_expiry_entry
            elif widget == self.dm_date_fmt_combo:
                fmt = self.dm_date_format_var.get()
                widget = self.dm_date_entry
            else:
                widget = self.dm_date_entry
                fmt = self.dm_date_format_var.get()
        else:
            widget = self.dm_date_entry
            fmt = self.dm_date_format_var.get()
        if widget is None:
            return
        text = widget.get()
        formatted = self._format_date_input(text, fmt)
        if formatted != text:
            widget.delete(0, "end")
            widget.insert(0, formatted)
        widget.icursor(len(widget.get()))
        # подсветка поля по валидности
        if widget is self.dm_expiry_entry:
            self._mark_expiry_status()
        else:
            self._mark_date_status()
        # обновляем живой макет
        self._update_live_mock()

    def _mark_entry_status(self, widget, text: str, date_format: str,
                           allow_future: bool) -> str | None:
        """Подсвечивает поле: красная рамка при неверном значении.
        Возвращает текст ошибки (None — поле пустое или валидно)."""
        if widget is None:
            return None
        err = self._validate_date_text(text, date_format, allow_future=allow_future)
        try:
            style = ttk.Style(self.root)
            bg = style.lookup("TEntry", "fieldbackground") or "#ffffff"
            err_bg = style.lookup("Error.TLabel", "foreground") or "#c0392b"
        except Exception:
            bg = "#ffffff"
            err_bg = "#c0392b"
        if err:
            widget.configure(background=err_bg)
        else:
            widget.configure(background=bg)
        return err

    def _mark_date_status(self) -> None:
        """Подсвечивает поле даты производства по валидности и
        показывает под полем текст первой ошибки."""
        err = self._mark_entry_status(
            getattr(self, "dm_date_entry", None),
            self.dm_date_var.get().strip(),
            self.dm_date_format_var.get(),
            allow_future=False,
        )
        label = getattr(self, "dm_date_error_label", None)
        if label is not None:
            label.configure(text=err or "")

    def _mark_expiry_status(self) -> None:
        """Подсвечивает поле срока годности по валидности и
        показывает под полем текст первой ошибки.
        Будущее допускается (это конечная дата)."""
        err = self._mark_entry_status(
            getattr(self, "dm_expiry_entry", None),
            self.dm_expiry_var.get().strip(),
            self.dm_expiry_format_var.get(),
            allow_future=True,
        )
        label = getattr(self, "dm_expiry_error_label", None)
        if label is not None:
            label.configure(text=err or "")

    def _validate_date_text(self, text: str, date_format: str = "ММ.ГГГГ",
                            allow_future: bool = False):
        """Проверяет дату (логика — в label_dates.validate_date_text)."""
        return validate_date_text(text, date_format, allow_future)

    def _invalid_date_reason(self) -> str | None:
        """Возвращает текст ошибки даты производства, если поле заполнено
        и невалидно, иначе None. Используется для блокировки генерации."""
        text = self.dm_date_var.get().strip()
        if self.dm_show_date_var.get() is False or not text:
            return None
        return self._validate_date_text(
            text, self.dm_date_format_var.get(), allow_future=False)

    def _invalid_expiry_reason(self) -> str | None:
        """Возвращает текст ошибки срока годности, если поле заполнено
        и невалидно, иначе None. Будущее всегда допускается."""
        text = self.dm_expiry_var.get().strip()
        if self.dm_show_expiry_var.get() is False or not text:
            return None
        return self._validate_date_text(
            text, self.dm_expiry_format_var.get(), allow_future=True)

    def _select_pdf(self) -> None:
        selected = filedialog.askopenfilenames(
            title="Выберите один или несколько PDF-файлов",
            initialdir=self._dialog_initial_dir(),
            filetypes=(("PDF files", "*.pdf"), ("All files", "*.*")),
        )
        if selected:
            paths = [Path(p) for p in selected]
            self._multi_source_files = paths
            self._remember_dir(str(paths[0].parent))
            for p in paths:
                self._add_recent_file(str(p))
                self._remember_recent("loaded", str(p))
            if len(paths) == 1:
                path = paths[0]
                self.source_var.set(str(path))
                self.combined_output_var.set(str(default_combined_output_path(path)))
            else:
                self.source_var.set(
                    f"{len(paths)} файлов: "
                    + "; ".join(str(p) for p in paths[:3])
                    + (" ..." if len(paths) > 3 else "")
                )
                self.combined_output_var.set(
                    str(default_combined_output_path(paths[0].parent))
                )
            self._update_output_controls()

    def _select_source_folder(self) -> None:
        selected = filedialog.askdirectory(
            title="Выберите папку с PDF-файлами",
            initialdir=self._dialog_initial_dir(),
        )
        if selected:
            self._multi_source_files = []
            path = Path(selected)
            self._remember_dir(str(path))
            self._remember_recent("loaded", str(path))
            self.source_var.set(str(path))
            self.combined_output_var.set(str(default_combined_output_path(path)))

    def _remember_recent(self, kind: str, path: str | Path) -> None:
        """Запоминает файл в буфере последних: kind = loaded / generated."""
        target = (self.recent_loaded if kind == "loaded"
                  else self.recent_generated)
        value = str(path)
        if not value:
            return
        if value in target:
            target.remove(value)
        target.insert(0, value)
        del target[10:]
        self._refresh_recent_lists()
        try:
            self._save_config()
        except Exception:
            pass

    def _refresh_recent_lists(self) -> None:
        """Перерисовывает списки последних загруженных/сгенерированных файлов."""
        pairs = (
            (getattr(self, "recent_loaded_list", None), self.recent_loaded),
            (getattr(self, "recent_generated_list", None), self.recent_generated),
        )
        for box, items in pairs:
            if box is None:
                continue
            try:
                box.delete(0, "end")
                for item in items:
                    box.insert("end", Path(item).name or item)
            except Exception:
                pass

    def _open_recent_item(self, box, items) -> None:
        """Двойной клик по списку — открыть файл или его папку."""
        try:
            index = int(box.curselection()[0])
            path = Path(items[index])
        except Exception:
            return
        try:
            target = path if path.is_dir() else path.parent
            os.startfile(str(target))
        except Exception:
            pass

    def _refresh_recent_menu(self) -> None:
        """Перестраивает подменю «Недавние файлы» из self.recent_files."""
        try:
            menu = getattr(self, "recent_menu", None)
            if menu is None:
                return
            menu.delete(0, "end")
            files = [p for p in self.recent_files if p and Path(p).exists()]
            if not files:
                menu.add_command(label="(пусто)", state="disabled")
                return
            for p in files[:10]:
                menu.add_command(
                    label=p,
                    command=lambda path=p: self._open_recent_file(path))
            menu.add_separator()
            menu.add_command(label="Очистить список", command=self._clear_recent_files)
        except Exception:
            pass

    def _clear_recent_files(self) -> None:
        self.recent_files = []
        self._refresh_recent_menu()
        self._save_config()

    def _add_recent_file(self, path: str) -> None:
        """Добавляет путь в начало списка недавних файлов (без дублей), макс. 15."""
        try:
            p = str(path)
            if not p:
                return
            if p in self.recent_files:
                self.recent_files.remove(p)
            self.recent_files.insert(0, p)
            del self.recent_files[15:]
            self._refresh_recent_menu()
        except Exception:
            pass

    def _open_recent_file(self, path: str) -> None:
        """Открывает недавний файл: для MS Excel-результата — открывает файл,
        для конвертера — подставляет в поле файла, для прочего — открывает."""
        if not Path(path).exists():
            messagebox.showwarning("Недавние файлы", f"Файл не найден:\n{path}\nУдалить его из списка?")
            self.recent_files = [p for p in self.recent_files if p != path]
            self._refresh_recent_menu()
            return
        suffix = Path(path).suffix.lower()
        # файл конвертера — подставляем в поле «Файл» конвертера
        if suffix in (".pdf", ".docx", ".doc", ".html", ".htm", ".txt", ".md", ".csv", ".xlsx", ".png", ".jpg", ".jpeg"):
            cmd = {".pdf": "PDF (.pdf)", ".docx": "Word (.docx)", ".doc": "Word (.docx)",
                   ".html": "HTML (.html)", ".htm": "HTML (.html)", ".txt": "TXT (.txt)",
                   ".md": "Markdown (.md)", ".csv": "CSV (.csv)", ".xlsx": "Excel (.xlsx)",
                   ".png": "PNG (.png)", ".jpg": "JPG (.jpg)", ".jpeg": "JPG (.jpg)"}
            frm = cmd.get(suffix)
            if frm and hasattr(self, "conv_file_var"):
                self.conv_file_var.set(path)
                self.conv_from_var.set(frm)
                self._conv_on_from_change()
                self._add_recent_file(path)
                self._select_tab("Конвертер")
                return
        # иначе просто открываем файл системным обработчиком
        try:
            os.startfile(path)  # type: ignore[attr-defined]
            self._add_recent_file(path)
        except OSError as exc:
            messagebox.showerror("Недавние файлы", f"Не удалось открыть файл:\n{exc}")

    def _conv_select_file(self) -> None:
        selected = filedialog.askopenfilename(title="Выберите файл для конвертации")
        if selected:
            self.conv_file_var.set(selected)
            self._add_recent_file(selected)

    def _conv_select_folder(self) -> None:
        """Выбирает папку для пакетной конвертации."""
        folder = filedialog.askdirectory(title="Выберите папку с файлами для конвертации")
        if folder:
            self.conv_folder_var.set(folder)
            self._remember_dir(folder)
            self.conv_folder_status.configure(
                text=f"Папка: {folder}")

    def _conv_folder_convert(self) -> None:
        """Конвертирует все файлы выбранного исходного формата в папке
        в целевой формат. Результат — рядом с каждым исходным файлом."""
        folder = self.conv_folder_var.get().strip()
        if not folder or not Path(folder).is_dir():
            messagebox.showwarning("Конвертер", "Сначала выберите папку с файлами.")
            return
        frm_label = self.conv_from_var.get()
        to = self.conv_to_var.get()
        # расширение исходного формата
        src_ext = ext_from_src_label(frm_label)
        if not src_ext:
            messagebox.showwarning("Конвертер", "Выберите исходный формат.")
            return
        if frm_label == to:
            messagebox.showinfo("Конвертер", "Исходный и целевой формат совпадают.")
            return
        if to not in self.conv_supported.get(frm_label, []):
            messagebox.showwarning(
                "Конвертер",
                f"Конверсия «{frm_label} → {to}» не поддерживается.")
            return
        # защита от повторного запуска, пока предыдущая пакетная конвертация идёт
        if getattr(self, "_conv_folder_running", False):
            messagebox.showinfo("Конвертер", "Пакетная конвертация уже выполняется. Подождите.")
            return
        files = sorted(
            p for p in Path(folder).iterdir()
            if p.is_file() and p.suffix.lower() == src_ext)
        if not files:
            messagebox.showinfo("Конвертер", f"В папке нет файлов формата {frm_label}.")
            return
        # запускаем в фоне, чтобы не блокировать интерфейс.
        # Флаг ставим В MAIN-ПОТОКЕ до старта, иначе два быстрых нажатия
        # создадут два потока (race-condition).
        self._conv_folder_running = True
        self.conv_folder_status.configure(text=f"Обработано 0/{len(files)}…")

        def work():
            try:
                self._work_folder(files, frm_label, to, folder)
            except Exception as exc:
                # интерфейс обновляем только через очередь событий
                self.events.put(("conv_folder_error", str(exc)))
        import threading as _th
        _th.Thread(target=work, daemon=True).start()

    def _work_folder(self, files: list, frm_label: str, to: str, folder: str) -> None:
        """Фоновая часть пакетной конвертации папки.

        Все обновления интерфейса отправляются через self.events и применяются
        в главном потоке (_drain_events): Tk нельзя трогать из фонового потока.
        """
        import datetime
        ok_count = fail_count = 0
        errors: list[tuple[str, str]] = []
        for i, src in enumerate(files):
            try:
                self._convert_impl(frm_label, to, src,
                                   self._conv_unique_target(src, to))
                ok_count += 1
            except Exception as exc:
                fail_count += 1
                errors.append((str(src), str(exc)))
            if i % 5 == 0:
                self.events.put(("conv_folder_progress", (i, len(files))))
        log_path = None
        if errors:
            # сохраняем лог ошибок рядом с папкой
            try:
                log_path = Path(folder) / f"ошибки_конвертации_{datetime.datetime.now().strftime('%Y%m%d_%H%M%S')}.txt"
                with open(log_path, "w", encoding="utf-8") as fh:
                    fh.write("Лог ошибок пакетной конвертации\n")
                    fh.write(f"Формат: {frm_label} → {to}\n")
                    fh.write(f"Папка: {folder}\n")
                    fh.write(f"Всего файлов: {len(files)}, ошибок: {fail_count}\n")
                    fh.write("=" * 50 + "\n")
                    for src, err in errors:
                        fh.write(f"{src}\n  -> {err}\n")
            except Exception:
                log_path = None
        self.events.put((
            "conv_folder_status",
            f"Готово: {ok_count} конвертировано, {fail_count} с ошибками.",
        ))
        self.events.put((
            "conv_folder_done",
            (ok_count, fail_count, str(log_path) if log_path else "", folder),
        ))

    @staticmethod
    def _conv_unique_target(src: Path, to: str) -> Path:
        """Возвращает уникальное имя файла результата (с номером, если уже есть)."""
        return conv_unique_target(src, to)

    def _conv_open_folder(self) -> None:
        """Открывает папку, где лежит выбранный файл (рядом с ним сохраняется результат)."""
        src = self.conv_file_var.get().strip()
        folder = str(Path(src).parent) if src and Path(src).parent.exists() else None
        if not folder:
            messagebox.showinfo("Открыть папку", "Сначала выберите файл для конвертации.")
            return
        try:
            os.startfile(folder)  # type: ignore[attr-defined]
        except OSError:
            messagebox.showerror("Открыть папку", f"Не удалось открыть папку:\n{folder}")

    def _conv_on_from_change(self, _event=None) -> None:
        """При смене исходного формата перестраивает список доступных целевых
        форматов — только реально поддерживаемые пары (чтобы не предлагать
        «не поддерживаются»)."""
        try:
            frm = self.conv_from_var.get()
            targets = self.conv_supported.get(frm, [])
            if not targets:
                return
            self.conv_to_combo.configure(values=tuple(targets))
            # ставим первый доступный целевой формат, если текущий не подходит
            if self.conv_to_var.get() not in targets:
                self.conv_to_var.set(targets[0])
        except Exception:
            pass

    def _conv_on_drop(self, event: object) -> None:
        """Обрабатывает перетаскивание файла в поле конвертера: подставляет
        путь в поле «Файл» и авто-подбирает исходный формат по расширению."""
        raw = getattr(event, "data", None)
        if not raw:
            return
        try:
            paths = _split_drop_paths(str(raw))
            cmd = {".pdf": "PDF (.pdf)", ".docx": "Word (.docx)", ".doc": "Word (.docx)",
                   ".html": "HTML (.html)", ".htm": "HTML (.html)", ".txt": "TXT (.txt)",
                   ".md": "Markdown (.md)", ".csv": "CSV (.csv)", ".xlsx": "Excel (.xlsx)",
                   ".png": "PNG (.png)", ".jpg": "JPG (.jpg)", ".jpeg": "JPG (.jpg)"}
            for p in paths:
                ext = Path(p).suffix.lower()
                if ext in cmd:
                    self.conv_file_var.set(p)
                    self.conv_from_var.set(cmd[ext])
                    self._conv_on_from_change()
                    self._add_recent_file(p)
                    return
        except Exception:
            pass

    def _conv_convert(self) -> None:
        """Конвертирует выбранный файл из выбранного формата в указанный формат
        (как простой конвертер). Форматы выбираются пользователем в выпадающих списках."""
        src = self.conv_file_var.get().strip()
        if not src or not Path(src).is_file():
            messagebox.showwarning("Конвертер", "Выберите файл для конвертации.")
            return
        src_path = Path(src)
        # формат берём из выпадающего списка «Из формата»
        frm_label = self.conv_from_var.get()
        to = self.conv_to_var.get()

        # расширение исходного файла должно соответствовать выбранному формату
        src_ext = src_path.suffix.lower()
        expected_ext = ext_from_src_label(frm_label)
        if expected_ext and src_ext != expected_ext and src_ext != ".doc" and src_ext != ".jpeg":
            messagebox.showwarning(
                "Конвертер",
                f"Вы выбрали формат «{frm_label}», но у файла расширение «{src_ext}».\n"
                "Выберите правильный формат в поле «Из формата».")
            return
        frm = frm_label

        if to == frm_label:
            messagebox.showinfo("Конвертер", "Исходный и целевой формат совпадают.")
            return

        # проверяем, что выбранная пара реально поддерживается
        if to not in self.conv_supported.get(frm_label, []):
            messagebox.showwarning(
                "Конвертер",
                f"Конверсия «{frm_label} → {to}» пока не поддерживается.\n"
                "Выберите доступный формат в выпадающем списке «В формат».")
            return

        # уникальное имя результата (с номером, если файл уже есть)
        target = conv_unique_target(src_path, to)
        saved_label = target.name
        if target != src_path.with_suffix(ext_from_dst_label(to)):
            saved_label = f"{target.name} (файл уже был)"
        try:
            self._convert_impl(frm, to, src_path, target)
            messagebox.showinfo("Конвертер", f"Создан файл:\n{target}")
        except Exception as exc:
            messagebox.showerror("Конвертер", f"Ошибка: {exc}")

    def _convert_impl(self, frm: str, to: str, src_path: Path, target: Path) -> None:
        """Выполняет конкретную конверсию. Логика вынесена в converter_utils.convert."""
        convert_file(frm, to, src_path, target,
                     table_cell_text=self._table_cell_text)

    @staticmethod
    def _table_cell_text(page, cell_bbox) -> str:
        """Собирает текст PDF-ячейки таблицы своими руками.

        Используется вместо table.extract()/extract() ус-aggregated, потому что
        extract() склеивает НАЛОЖЕННЫЕ тексты в PDF (скрытый слой поверх видимого)
        посимвольно, давая мусор вида «Н1е2 .с0р5а...». Здесь мы берём линии
        get_text("dict") внутри bbox ячейки и на каждой y-строке оставляем только
        самую левую линию (с минимальным x0) — это отбрасывает скрытый дубль,
        который обычно лежит правее и на той же высоте.
        """
        if page is None:
            return ""
        x0_c, y0_c, x1_c, y1_c = (float(v) for v in cell_bbox)
        # собираем строки текста внутри ячейки
        lines = []
        for block in page.get_text("dict").get("blocks", []):
            if block.get("type") != 0:
                continue
            for line in block.get("lines", []):
                bx0, by0, bx1, by1 = line.get("bbox", [0, 0, 0, 0])
                # линия пересекает ячейку по горизонтали и полностью внутри по вертикали
                if bx0 >= x1_c or bx1 <= x0_c or by1 <= y0_c or by0 >= y1_c:
                    continue
                # вертикальный центр линии должен быть в пределах ячейки
                cy = (by0 + by1) / 2
                if not (y0_c <= cy <= y1_c):
                    continue
                text = "".join(span.get("text", "") for span in line.get("spans", []))
                if text.strip():
                    lines.append((bx0, cy, text))
        if not lines:
            return ""
        # группируем в y-строки и берём самую левую линию в каждой
        from collections import defaultdict
        rows = defaultdict(list)
        for bx, cy, text in lines:
            rows[round(cy)].append((bx, text))
        parts = []
        for cy in sorted(rows):
            best = min(rows[cy], key=lambda z: z[0])
            parts.append(best[1])
        return "\n".join(parts)

    def _build_size_stepper(self, parent, var, command=None) -> ttk.Frame:
        """Поле высоты текста со встроенными стрелками ▲/▼ (5–10, шаг 1).

        Используется классический tk.Spinbox — стрелки нарисованы внутри
        самой строки с цифрой (как в «Этикетке»). command вызывается при
        изменении, чтобы обновить живой макет/предпросмотр."""
        st = ttk.Frame(parent)

        def _clamp_value() -> None:
            try:
                v = float(var.get())
            except (ValueError, TypeError):
                v = 5.0
            v = max(5.0, min(10.0, round(v)))
            var.set(str(int(v)))

        def _on_arrow() -> None:
            _clamp_value()
            if command:
                command()

        def _on_commit(_e=None) -> None:
            _clamp_value()
            if command:
                command()

        spin = tk.Spinbox(
            st, from_=5, to=10, increment=1, width=3,
            textvariable=var, justify="center",
            command=_on_arrow, wrap=False,
        )
        spin.pack(side="left")
        spin.bind("<FocusOut>", _on_commit)
        spin.bind("<Return>", _on_commit)
        return st

    def _et_build_size_stepper(self, parent, var) -> ttk.Frame:
        """Степпер «Этикетки»: 5–10 с обновлением живого предпросмотра."""
        return self._build_size_stepper(parent, var, self._schedule_et_preview)

    def _et_format_date(self, entry: "ttk.Entry", fmt_var: object) -> None:
        """Форматирует поле даты по маске: только цифры + автоподстановка точек.

        Читает содержимое поля, оставляет только цифры, расставляет точки по
        выбранному формату (ДД.ММ.ГГГГ / ММ.ГГГГ) и обрезает до максимальной
        длины формата. Вызывается при каждом вводе (форматирует, не давая
        выйти за формат). После правки запускает живой предпросмотр."""
        fmt = fmt_var.get()
        max_digits, dots, segments = self._et_mask_pattern(fmt)
        txt = entry.get()
        digits = "".join(ch for ch in txt if ch.isdigit())
        digits = digits[:max_digits]  # ограничение по количеству цифр формата
        parts = []
        pos = 0
        # разбиение по цифровым позициям: ДД.ММ.ГГГГ = 2.2.4, ММ.ГГГГ = 2.4
        if fmt == "ММ.ГГГГ":
            parts.append(digits[:2])
            parts.append(digits[2:])
        else:
            parts.append(digits[:2])
            parts.append(digits[2:4])
            parts.append(digits[4:])
        # точка ставится только перед группой, в которой уже есть цифры
        # (никаких висячих точек в конце неполного ввода)
        out = ""
        for i, p in enumerate(parts):
            if i > 0 and p:
                out += "."
            out += p
        formatted = out
        if formatted != txt:
            entry.delete(0, "end")
            entry.insert(0, formatted)
        # когда дата введена полностью — проверяем, существует ли она
        err_var = (self.et_date_error_var
                   if entry is self.et_date_entry else self.et_expiry_error_var)
        if len(digits) == max_digits:
            problem = validate_date_text(formatted, fmt, allow_future=True)
            err_var.set(problem or "")
        else:
            err_var.set("")
        self._schedule_et_preview()

    @staticmethod
    def _et_mask_pattern(fmt: str) -> tuple[int, int, list[int]]:
        """Возвращает (макс. число цифр, итоговая длина, позиции точек).

        Для ДД.ММ.ГГГГ — 8 цифр, длина с точками 10; для ММ.ГГГГ — 6 цифр,
        длина 7. Позиции точек по цифровому счёту не нужны — разбиение
        выполняется в _et_format_date по группам цифр."""
        if "ММ.ГГГГ" == fmt:
            return 6, 7, [2]
        return 8, 10, [2, 4]

    @staticmethod
    def _gs1_check_digit(body: str) -> int:
        """Контрольная цифра GS1 (mod 10) — делегирует в converter_utils
        (единая точка правды, дубль убран)."""
        return gs1_check_digit(body)

    @classmethod
    def _et_gtin_parse(cls, raw: str) -> tuple[str, str, str]:
        """Разбирает GTIN по стандарту GS1: допускаются 8, 12, 13 и 14 цифр.

        Возвращает (gtin13, message, error):
          gtin13 — номер, приведённый к EAN-13 (13 цифр), либо "";
          message — пояснение соответствия, например
                    «GTIN-14 04630196122994 = GTIN-13 (EAN-13) 4630196122994»;
          error — текст ошибки либо "".
        """
        digits = "".join(ch for ch in (raw or "") if ch.isdigit())
        if not digits:
            return "", "", ""
        kinds = {8: "GTIN-8", 12: "GTIN-12 (UPC-A)",
                 13: "GTIN-13 (EAN-13)", 14: "GTIN-14"}
        kind = kinds.get(len(digits))
        if kind is None:
            return "", "", "не соответствует коду: нужно 8, 12, 13 или 14 цифр"
        # контрольная цифра неверна — исправляем её автоматически, чтобы номер
        # можно было напечатать, и сообщаем об исправлении в подсказке
        corrected_note = ""
        expected = cls._gs1_check_digit(digits[:-1])
        if expected != int(digits[-1]):
            entered = digits
            digits = digits[:-1] + str(expected)
            corrected_note = (f"; контрольная цифра исправлена: "
                              f"{entered[-1]} → {digits[-1]}")
        if len(digits) == 13:
            gtin13 = digits
        elif len(digits) == 8:
            base = "00000" + digits[:7]
            gtin13 = base + str(cls._gs1_check_digit(base))
        elif len(digits) == 12:
            base = "0" + digits[:11]
            gtin13 = base + str(cls._gs1_check_digit(base))
        else:  # 14 цифр
            if not digits.startswith("0"):
                return "", "", ("GTIN-14 с индикатором упаковки не 0 нельзя "
                                "напечатать как EAN-13")
            gtin13 = digits[1:]
        message = f"{kind} {digits}"
        if gtin13 != digits:
            message += f" = GTIN-13 (EAN-13) {gtin13}"
        message += corrected_note
        return gtin13, message, ""

    _ET_GTIN_HELP = (
        "GTIN — глобальный номер товара по стандарту GS1.\n"
        "Последняя цифра — контрольная (MOD-10).\n\n"
        "ФОРМАТЫ\n"
        "• GTIN-8 — 7 цифр + контрольная (малые упаковки)\n"
        "• GTIN-12 (UPC-A) — 11 + контрольная\n"
        "• GTIN-13 (EAN-13) — 12 + контрольная, наносится на упаковку\n"
        "• GTIN-14 — 13 + контрольная, транспортная/складская упаковка\n\n"
        "ЗАЧЕМ 14 ЦИФР И ПОЧЕМУ 0\n"
        "14 цифр — единый формат GS1 и «Честного знака»: в нём хранят и штучный "
        "товар, и коробку. Первая цифра GTIN-14 — индикатор упаковки: 0 — штучный "
        "товар, 1–8 — уровни вложенности, 9 — весовой товар.\n"
        "GTIN-13 дополняют нулём слева: 4601234567893 и 04601234567893 — один и "
        "тот же номер.\n\n"
        "ПРЕФИКС GS1 — НЕ СТРАНА ПРОИЗВОДСТВА\n"
        "Первые 2–3 цифры — код национальной организации, где владелец "
        "зарегистрировал номер: 460–469 Россия · 481 Беларусь · 487 Казахстан · "
        "400–440 Германия · 690–699 Китай · 00–13 США/Канада. Товар с префиксом "
        "460 может быть произведён в Китае: префикс отвечает «кто зарегистрировал», "
        "а не «где сделали».\n\n"
        "В ПРОГРАММЕ\n"
        "Принимаются 8, 12, 13 и 14 цифр. Неверная контрольная цифра исправляется "
        "автоматически — в подсказке видно, какая была и какая стала. Для печати "
        "номер приводится к EAN-13."
    )

    def _et_gtin_help_schedule(self, _event=None) -> None:
        """Показывает окно правил GTIN после короткой задержки наведения."""
        # отменяем возможное отложенное закрытие, но НЕ планируем новое
        self._et_gtin_help_enter()
        job = getattr(self, "_et_gtin_help_job", None)
        if job:
            try:
                self.root.after_cancel(job)
            except Exception:
                pass
            self._et_gtin_help_job = None
        try:
            self._et_gtin_help_job = self.root.after(250, self._et_show_gtin_help)
        except Exception:
            self._et_gtin_help_job = None

    def _et_gtin_help_cancel(self, _event=None) -> None:
        """Отменяет отложенный показ и прячет окно с небольшой задержкой,
        чтобы курсор успел перейти на само окно."""
        job = getattr(self, "_et_gtin_help_job", None)
        if job:
            try:
                self.root.after_cancel(job)
            except Exception:
                pass
            self._et_gtin_help_job = None
        self._et_gtin_help_leave()

    def _et_gtin_help_hide(self, _event=None) -> None:
        self._et_gtin_help_hide_job = None
        win = getattr(self, "_et_gtin_help_win", None)
        if win is not None:
            try:
                win.destroy()
            except Exception:
                pass
            self._et_gtin_help_win = None

    def _et_gtin_help_enter(self, _event=None) -> None:
        """Курсор на самом окне подсказки — не закрываем его."""
        job = getattr(self, "_et_gtin_help_hide_job", None)
        if job:
            try:
                self.root.after_cancel(job)
            except Exception:
                pass
            self._et_gtin_help_hide_job = None

    def _et_gtin_help_leave(self, _event=None) -> None:
        """Курсор ушёл с подсказки — закрываем окно с задержкой."""
        job = getattr(self, "_et_gtin_help_hide_job", None)
        if job:
            try:
                self.root.after_cancel(job)
            except Exception:
                pass
        try:
            self._et_gtin_help_hide_job = self.root.after(
                300, self._et_gtin_help_hide)
        except Exception:
            self._et_gtin_help_hide_job = None

    def _et_show_gtin_help(self) -> None:
        """Окно-подсказка: форматы GTIN, смысл 14 цифр и ведущего нуля,
        префиксы стран и проверка контрольной цифры."""
        self._et_gtin_help_job = None
        self._et_gtin_help_hide()
        try:
            win = tk.Toplevel(self.root)
            win.overrideredirect(True)
            win.attributes("-topmost", True)
            border = tk.Frame(win, background="#c9d2e0")
            border.pack(fill="both", expand=True)
            body = tk.Frame(border, background="#ffffff", padx=14, pady=12)
            body.pack(padx=1, pady=1, fill="both", expand=True)
            tk.Label(body, text="GTIN по стандарту GS1", background="#ffffff",
                     font=("Segoe UI", 10, "bold"), anchor="w").pack(anchor="w")
            tk.Message(body, text=self._ET_GTIN_HELP, width=430, justify="left",
                       background="#ffffff", font=("Segoe UI", 9)).pack(
                           anchor="w", pady=(6, 0))
            win.bind("<Enter>", self._et_gtin_help_enter)
            win.bind("<Leave>", self._et_gtin_help_leave)
            win.bind("<Button-1>", lambda _e: self._et_gtin_help_hide())
            win.update_idletasks()
            _center_window_over(win, self.root)
            self._et_gtin_help_win = win
        except Exception:
            self._et_gtin_help_win = None

    def _et_gtin_input(self, *_args) -> None:
        """Фильтр ввода GTIN: только цифры (до 14), подсказка о соответствии.

        Буквы отбрасываются. Справа от поля показывается либо красная ошибка
        («не соответствует коду»), либо пояснение, какому EAN-13 соответствует
        введённый номер (GTIN-8/12/13/14)."""
        if getattr(self, "_et_gtin_guard", False):
            return
        self._et_gtin_guard = True
        try:
            raw = self.et_gtin_var.get()
            digits = "".join(ch for ch in raw if ch.isdigit())[:14]
            if digits != raw:
                self.et_gtin_var.set(digits)
            gtin13, message, error = self._et_gtin_parse(digits)
            if not digits:
                self.et_gtin_hint_var.set("")
            elif error:
                # error уже начинается с «не соответствует…» — только капитализация
                self.et_gtin_hint_var.set(error[0].upper() + error[1:])
                self.et_gtin_hint_label.configure(foreground="#c62828")
            else:
                self.et_gtin_hint_var.set(message)
                self.et_gtin_hint_label.configure(foreground="#1a7f37")
        finally:
            self._et_gtin_guard = False
        self._schedule_et_preview()

    def _et_collect(self, silent: bool = False) -> dict | None:
        """Собирает данные этикетки из полей и валидирует даты.

        Возвращает словарь с параметрами или None, если есть ошибка. Если
        silent=False — показывает сообщение об ошибке. Даты приводятся к
        выбранному формату (ДД.ММ.ГГГГ / ММ.ГГГГ). В silent-режиме (живой
        предпросмотр) ошибки не всплывают окнами, а просто возвращают None.
        """
        gtin, _gtin_msg, gtin_error = self._et_gtin_parse(self.et_gtin_var.get())
        name = self.et_name_var.get().strip()
        batch = self.et_batch_var.get().strip()
        date_raw = self.et_date_var.get().strip()
        expiry_raw = self.et_expiry_var.get().strip()
        date_fmt = self.et_date_format_var.get()
        expiry_fmt = self.et_expiry_format_var.get()

        if gtin_error:
            if not silent:
                messagebox.showerror("Этикетка", f"GTIN {gtin_error}.")
                return None
            # в live-режиме некорректный GTIN не блокирует предпросмотр
            gtin = ""

        def _norm_date(raw: str, fmt: str) -> str:
            # проверяем календарную корректность (31.02, 32.01 и т.п.)
            problem = validate_date_text(raw, fmt, allow_future=True)
            if problem:
                raise ValueError(problem)
            return normalize_date(raw, fmt)

        try:
            date = _norm_date(date_raw, date_fmt) if date_raw else ""
        except ValueError:
            if silent:
                date = ""  # неполная дата в live-режиме — просто не рисуем её
            else:
                messagebox.showerror("Этикетка", f"Неверный формат даты: {date_raw}")
                return None
        try:
            expiry = _norm_date(expiry_raw, expiry_fmt) if expiry_raw else ""
        except ValueError:
            if silent:
                expiry = ""  # неполный срок в live-режиме — просто не рисуем
            else:
                messagebox.showerror("Этикетка", f"Неверный формат срока: {expiry_raw}")
                return None

        if not (gtin or name or date or expiry or batch):
            if not silent:
                messagebox.showwarning(
                    "Этикетка", "Заполните хотя бы одно поле: GTIN, наименование, "
                                "дату производства, срок годности или партию.")
            return None

        def _fstr(v: str) -> float | None:
            try:
                x = float(v)
                return x if x > 0 else None
            except (ValueError, TypeError):
                return None

        return {
            "gtin": gtin,
            "name": name,
            "production_date": date,
            "expiry": expiry,
            "batch": batch,
            "heading": self.et_heading_var.get().strip(),
            "bold_name": bool(self.et_bold_name_var.get()),
            "bold_date": bool(self.et_bold_date_var.get()),
            "bold_expiry": bool(self.et_bold_expiry_var.get()),
            "bold_batch": bool(self.et_bold_batch_var.get()),
            "size_name": _fstr(self.et_size_name_var.get()),
            "size_date": _fstr(self.et_size_date_var.get()),
            "size_expiry": _fstr(self.et_size_expiry_var.get()),
            "size_batch": _fstr(self.et_size_batch_var.get()),
            "show_barcode": bool(self.et_show_gtin_var.get()),
        }

    def _et_render_to_png(self, target_png: Path, dpi: int = 170,
                          silent: bool = False,
                          target_size: tuple[int, int] | None = None,
                          params: dict | None = None,
                          size: tuple[float, float] | None = None) -> str:
        """Генерирует этикетку во временный PDF и рендерит её в PNG.

        Если задан target_size, PDF растеризуется сразу в этом размере
        (векторный рендер): линии и буквы остаются чёткими, без растягивания
        битмапа. Возвращает пустую строку при успехе или текст ошибки. При
        silent=True (живой предпросмотр) ошибки валидации не всплывают окнами.

        params/size передаются вызывающим из главного потока — в фоновом
        потоке Tk-переменные читать нельзя."""
        import tempfile
        from converter import generate_ean_label_pdf
        if params is None:
            params = self._et_collect(silent=silent)
        if params is None:
            return "Данные не заполнены"
        if size is None:
            try:
                size = self._parse_label_size(self.et_size_var.get())
            except ValueError:
                return "Выберите корректный размер этикетки"
        size_w, size_h = size
        tmp_pdf = Path(tempfile.gettempdir()) / "dctools_ean_label.pdf"
        if tmp_pdf.exists():
            tmp_pdf.unlink()
        pages, err, _sp = generate_ean_label_pdf(
            tmp_pdf,
            label_w_mm=size_w,
            label_h_mm=size_h,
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
            draw_border=True,   # рамка — только для наглядности в предпросмотре
        )
        if err:
            return err
        if pages == 0 or not tmp_pdf.is_file():
            return "Этикетка не создана"
        import fitz
        with fitz.open(str(tmp_pdf)) as doc:
            page = doc[0]
            if target_size:
                tw = max(int(target_size[0]), 1)
                th = max(int(target_size[1]), 1)
                zoom = min(tw / page.rect.width, th / page.rect.height)
                pix = page.get_pixmap(matrix=fitz.Matrix(zoom, zoom),
                                      alpha=False)
            else:
                pix = page.get_pixmap(dpi=dpi, alpha=False)
            pix.save(str(target_png))
        return ""

    def _et_recenter_preview(self, _event=None) -> None:
        """Держит изображение этикетки по центру канваса предпросмотра.

        Вызывается при изменении размера канваса."""
        try:
            if not self.et_preview_canvas.find_withtag("et_label_img"):
                return
            cw = max(self.et_preview_canvas.winfo_width(), 1)
            ch = max(self.et_preview_canvas.winfo_height(), 1)
            self.et_preview_canvas.coords("et_label_img", cw / 2, ch / 2)
        except Exception:
            pass

    def _et_preview(self, silent: bool = False) -> None:
        """Показывает предпросмотр этикетки на канвасе (в фоновом потоке).

        При silent=True (живой предпросмотр) ошибки валидации полей не
        всплывают окнами — канвас остаётся с прошлым содержимым."""
        # защита от повторного запуска
        if getattr(self, "_et_preview_busy", False):
            return
        # страница скрыта — не генерируем предпросмотр впустую (zint дорогой,
        # а переключение вкладок не должно выглядеть как «пересборка»)
        try:
            if not self._page_is_visible("Этикетка"):
                return
        except Exception:
            pass
        params = self._et_collect(silent=silent)
        if params is None:
            if silent:
                self.et_status_var.set(
                    "Предпросмотр не обновлён: проверьте GTIN и заполненные поля")
            return
        self.et_status_var.set("Генерация предпросмотра...")
        self._et_preview_busy = True

        # реальный (физический) размер этикетки в мм — из выбранного размера
        try:
            size_w, size_h = self._parse_label_size(self.et_size_var.get())
        except ValueError:
            size_w, size_h = 30.0, 20.0
        # dpi экрана: при 96 dpi 1 px == 1 pt; 1 мм = dpi/25.4 px
        try:
            dpi = self.root.winfo_fpixels("1i")
        except Exception:
            dpi = 96.0
        mm_to_px = dpi / 25.4
        # 1:1 — реальный физический размер; иначе увеличиваем для читаемости
        try:
            zoom_1to1 = bool(self.et_zoom_var.get())
        except Exception:
            zoom_1to1 = True
        real_w = max(int(round(size_w * mm_to_px)), 40)
        real_h = max(int(round(size_h * mm_to_px)), 40)
        if zoom_1to1:
            target_w, target_h = real_w, real_h
        else:
            # размеры канваса: winfo_* может вернуть 1 до применения геометрии,
            # поэтому подстраховываемся настроенными width/height
            try:
                canvas_w = self.et_preview_canvas.winfo_width()
                if canvas_w <= 1:
                    canvas_w = int(self.et_preview_canvas.cget("width"))
            except Exception:
                canvas_w = 360
            try:
                canvas_h = self.et_preview_canvas.winfo_height()
                if canvas_h <= 1:
                    canvas_h = int(self.et_preview_canvas.cget("height"))
            except Exception:
                canvas_h = 320
            canvas_w = max(canvas_w, 120)
            canvas_h = max(canvas_h, 120)
            scale = min(canvas_w / real_w, canvas_h / real_h)
            scale = max(1.0, min(scale, 4.0))
            target_w = max(int(round(real_w * scale)), 40)
            target_h = max(int(round(real_h * scale)), 40)

        def work() -> None:
            png = Path(__import__("tempfile").gettempdir()) / "gigatool" / "et_preview.png"
            try:
                png.parent.mkdir(parents=True, exist_ok=True)
                # растеризуем PDF сразу в целевом размере: векторный рендер
                # даёт чёткие линии и текст без растягивания битмапа
                err = self._et_render_to_png(
                    png, silent=silent, target_size=(target_w, target_h),
                    params=params, size=(size_w, size_h))
                if err:
                    self.events.put(("et_preview_done", {"error": err}))
                    return
                if not png.is_file():
                    self.events.put(("et_preview_done", {"error": "Не удалось создать предпросмотр"}))
                    return
                from PIL import Image
                img = Image.open(str(png))
                # 1:1 — реальный физический размер; иначе увеличение для
                # читаемости; этикетка выглядит как после печати
                nw, nh = target_w, target_h
                if (nw, nh) != img.size:
                    img = img.resize((nw, nh), Image.LANCZOS)
                # сохраняем ИМЕННО масштабированное изображение: обработчик
                # читает файл заново, поэтому исходный PNG давал бы всегда
                # один и тот же размер
                scaled_png = png.with_name("et_preview_scaled.png")
                try:
                    img.save(str(scaled_png))
                    out_png = scaled_png
                except Exception:
                    out_png = png
                self.events.put(("et_preview_done",
                                 {"png": str(out_png), "sized": (nw, nh),
                                  "real_mm": (size_w, size_h),
                                  "mm_per_px": 1.0 / mm_to_px}))
            except Exception as exc:
                self.events.put(("et_preview_done", {"error": f"Ошибка: {exc}"}))

        threading.Thread(target=work, daemon=True).start()

    def _et_print(self) -> None:
        """Генерирует этикетку в PDF и печатает через диалог выбора принтера."""
        import tempfile
        from converter import (generate_ean_label_pdf, print_pdf_windows,
                               choose_printer_windows)
        params = self._et_collect()
        if params is None:
            return
        try:
            size_w, size_h = self._parse_label_size(self.et_size_var.get())
        except ValueError:
            messagebox.showerror("Этикетка", "Выберите корректный размер этикетки")
            return
        # сначала спрашиваем принтер и настройки — печать не должна уходить
        # молча на принтер по умолчанию
        printer, p_err = choose_printer_windows()
        if p_err:
            messagebox.showerror("Печать", p_err)
            return
        if not printer:
            return  # пользователь отказался от печати
        self.et_status_var.set(f"Подготовка к печати: {printer}...")
        self.et_print_btn.configure(state="disabled")

        tmp_pdf = Path(tempfile.gettempdir()) / "dctools_ean_print.pdf"
        if tmp_pdf.exists():
            tmp_pdf.unlink()
        pages, err, _sp = generate_ean_label_pdf(
            tmp_pdf,
            label_w_mm=size_w, label_h_mm=size_h,
            gtin=params["gtin"], name=params["name"],
            production_date=params["production_date"], expiry=params["expiry"],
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
        self.et_print_btn.configure(state="normal")
        if err or pages == 0:
            messagebox.showerror("Этикетка", err or "Этикетка не создана")
            self.et_status_var.set(err or "Ошибка печати")
            return
        p_err = print_pdf_windows(tmp_pdf, printer)
        if p_err:
            messagebox.showerror("Печать", p_err)
            self.et_status_var.set("Ошибка печати")
            return
        self.et_status_var.set(f"Этикетка отправлена на печать: {printer}")
        self._append_log(
            f"Печать этикетки EAN-13 на «{printer}»: {tmp_pdf.name}\n", "ok")

    @staticmethod
    def _et_safe_filename_part(text: str, limit: int = 40) -> str:
        """Приводит часть имени файла к безопасному виду для Windows:
        убирает запрещённые символы, пробелы заменяет подчёркиваниями."""
        import re
        cleaned = re.sub(r'[\\/:*?"<>|\r\n\t]+', "-", str(text or ""))
        cleaned = re.sub(r"\s+", "_", cleaned.strip())
        cleaned = cleaned.strip(" ._-")
        return cleaned[:limit].strip(" ._-")

    def _et_suggest_pdf_name(self, params: dict, size_w: float,
                             size_h: float) -> str:
        """Имя файла по умолчанию: наименование и GTIN, а если их нет —
        дата и время сохранения. Размер этикетки добавляется всегда."""
        import datetime
        parts = ["Этикетка"]
        name = self._et_safe_filename_part(params.get("name") or "")
        gtin = self._et_safe_filename_part(params.get("gtin") or "")
        if name:
            parts.append(name)
        if gtin:
            parts.append(gtin)
        if not name and not gtin:
            parts.append(datetime.datetime.now().strftime("%Y-%m-%d_%H-%M-%S"))
        parts.append(f"{size_w:g}x{size_h:g}")
        return "_".join(parts) + ".pdf"

    @staticmethod
    def _et_unique_path(path: Path) -> tuple[Path, bool]:
        """Не даёт перезаписать существующий файл: сначала добавляет время
        сохранения, затем порядковый номер. Возвращает путь и признак
        переименования."""
        if not path.exists():
            return path, False
        import datetime
        stamp = datetime.datetime.now().strftime("%H-%M-%S")
        candidate = path.with_name(f"{path.stem}_{stamp}{path.suffix}")
        n = 2
        while candidate.exists():
            candidate = path.with_name(f"{path.stem}_{stamp}_{n}{path.suffix}")
            n += 1
        return candidate, True

    def _et_save_pdf(self) -> None:
        """Сохраняет этикетку в PDF. Страница PDF — ровно размер этикетки."""
        from converter import generate_ean_label_pdf
        params = self._et_collect()
        if params is None:
            return
        try:
            size_w, size_h = self._parse_label_size(self.et_size_var.get())
        except ValueError:
            messagebox.showerror("Этикетка", "Выберите корректный размер этикетки")
            return
        target = filedialog.asksaveasfilename(
            title="Сохранить этикетку в PDF",
            initialdir=self._dialog_initial_dir(),
            defaultextension=".pdf",
            filetypes=[("PDF-файл", "*.pdf")],
            initialfile=self._et_suggest_pdf_name(params, size_w, size_h),
        )
        if not target:
            return
        target_path, renamed = self._et_unique_path(Path(target))
        pages, err, saved = generate_ean_label_pdf(
            target_path,
            label_w_mm=size_w, label_h_mm=size_h,
            gtin=params["gtin"], name=params["name"],
            production_date=params["production_date"], expiry=params["expiry"],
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
        if err or pages == 0:
            self.et_status_var.set(err or "Ошибка сохранения PDF")
            messagebox.showerror("Этикетка", err or "Этикетка не создана")
            return
        if renamed:
            self.et_status_var.set(
                f"PDF сохранён: {saved.name} (имя было занято)")
            self._append_log(
                f"Файл с таким именем уже существовал — сохранено как {saved.name}\n",
                "info")
        else:
            self.et_status_var.set(f"PDF сохранён: {saved}")
            self._append_log(f"Этикетка сохранена в PDF: {saved}\n", "ok")
        # запоминаем файл, чтобы кнопка «Открыть папку» вела туда
        self._et_last_pdf = str(saved)
        self._remember_recent("generated", str(saved))

    def _et_open_folder(self) -> None:
        """Открывает папку с последним сохранённым PDF этикетки.

        Если файл ещё не сохраняли — открывает папку по умолчанию (ту же,
        что предлагается в диалоге сохранения)."""
        folder = ""
        last = getattr(self, "_et_last_pdf", "")
        if last:
            try:
                folder = str(Path(last).parent)
            except Exception:
                folder = ""
        if not folder:
            try:
                folder = self._dialog_initial_dir()
            except Exception:
                folder = ""
        try:
            os.startfile(folder)  # type: ignore[attr-defined]
            self.et_status_var.set(f"Открыта папка: {folder}")
        except Exception as exc:
            messagebox.showerror("Этикетка", f"Не удалось открыть папку:\n{exc}")

    def _et_open_preview_window(self) -> None:
        """Открывает предпросмотр этикетки в отдельном окне (увеличенный).

        PDF-страница рендерится сразу в нужном масштабе, а не растягивается
        растровый PNG — поэтому текст и линии остаются резкими (эффект
        векторного качества) при любом увеличении."""
        import tempfile
        from converter import generate_ean_label_pdf
        params = self._et_collect()
        if params is None:
            return
        try:
            size_w, size_h = self._parse_label_size(self.et_size_var.get())
        except ValueError:
            messagebox.showerror("Этикетка", "Выберите корректный размер этикетки")
            return
        tmp_pdf = Path(tempfile.gettempdir()) / "dctools_et_window.pdf"
        if tmp_pdf.exists():
            tmp_pdf.unlink()
        pages, err, saved = generate_ean_label_pdf(
            tmp_pdf,
            label_w_mm=size_w, label_h_mm=size_h,
            gtin=params["gtin"], name=params["name"],
            production_date=params["production_date"], expiry=params["expiry"],
            batch=params["batch"], heading=params["heading"],
            bold_name=params["bold_name"], bold_date=params["bold_date"],
            bold_expiry=params["bold_expiry"], bold_batch=params["bold_batch"],
            size_name=params["size_name"], size_date=params["size_date"],
            size_expiry=params["size_expiry"], size_batch=params["size_batch"],
            show_barcode=params["show_barcode"],
            draw_border=True,  # рамка только в предпросмотре
        )
        if err or pages == 0:
            messagebox.showerror("Этикетка", err or "Не удалось построить этикетку")
            return
        import fitz
        with fitz.open(str(saved)) as doc:
            page = doc[0]
            # рендер сразу в конечном разрешении: до 760 px по большей стороне
            zoom = min(760.0 / page.rect.width, 760.0 / page.rect.height)
            zoom = max(zoom, 1.0)
            pix = page.get_pixmap(matrix=fitz.Matrix(zoom, zoom), alpha=False)
            png = Path(tempfile.gettempdir()) / "gigatool" / "et_preview_window.png"
            png.parent.mkdir(parents=True, exist_ok=True)
            pix.save(str(png))
        from PIL import ImageTk
        win = tk.Toplevel(self.root)
        self._add_dialog_logo(win)
        win.title("Предпросмотр этикетки")
        win.transient(self.root)
        photo = ImageTk.PhotoImage(file=str(png))
        holder = tk.Label(win, image=photo, bg="#ffffff", bd=1, relief="solid")
        holder.image = photo  # держим ссылку, иначе изображение исчезнет
        holder.pack(padx=12, pady=(12, 6))
        ttk.Label(win, text=f"Этикетка {size_w:g}×{size_h:g} мм").pack(pady=(0, 10))
        _center_window_over(win, self.root)
        win.lift()
        win.focus_set()

    def _select_output_file(self) -> None:
        current_text = self.combined_output_var.get().strip()
        current_path = Path(current_text) if current_text else None
        selected = filedialog.asksaveasfilename(
            title="Выберите общий CSV-файл",
            initialdir=str(current_path.parent) if current_path else None,
            initialfile=current_path.name if current_path else None,
            defaultextension=".csv",
            filetypes=(("CSV files", "*.csv"), ("All files", "*.*")),
            confirmoverwrite=False,
        )
        if selected:
            self.combined_output_var.set(selected)

    def _open_output_folder(self) -> None:
        target = self.last_output_dir
        if target and Path(target).is_dir():
            try:
                os.startfile(target)  # type: ignore[attr-defined]
                return
            except OSError:
                pass
        messagebox.showinfo(
            "Папка не найдена",
            "Сначала выполните конвертацию, чтобы было что открыть.",
        )

    def _export_excel(self) -> None:
        codes = list(self._last_codes)
        if not codes:
            messagebox.showinfo(
                "Нет данных",
                "Сначала выполните конвертацию, чтобы появились коды.",
            )
            return
        default_dir = self._dialog_initial_dir()
        selected = filedialog.asksaveasfilename(
            title="Сохранить Excel-файл",
            initialdir=default_dir,
            initialfile="Коды_маркировки.xlsx",
            defaultextension=".xlsx",
            filetypes=(("Excel files", "*.xlsx"), ("All files", "*.*")),
            confirmoverwrite=False,
        )
        if not selected:
            return
        path = Path(selected)
        try:
            write_codes_xlsx(path, codes, escape_mode=self.escape_mode_var.get())
        except Exception as exc:
            messagebox.showerror("Ошибка", f"Не удалось сохранить Excel-файл:\n{exc}")
            return
        self.last_output_dir = str(path.parent)
        self.status_var.set("Excel-файл сохранён")
        self._remember_recent("generated", str(path))
        self._append_log(f"Excel сохранён: {path}\n  Листов: 10 (все варианты)\n\n")
        messagebox.showinfo("Готово", f"Excel-файл сохранён:\n{path}")

    def _open_codes_dialog(self) -> None:
        codes = list(self._last_codes)
        if not codes:
            messagebox.showinfo(
                "Нет данных",
                "Сначала выполните конвертацию, чтобы появились коды.",
            )
            return

        def display_mc(mc: MarkingCode) -> str:
            return apply_escape_mode(full_code_str(mc), self.escape_mode_var.get())

        dialog = tk.Toplevel(self.root)
        self._add_dialog_logo(dialog)
        dialog.title("Открыть код")
        dialog.geometry("860x560")
        dialog.minsize(620, 380)
        dialog.transient(self.root)
        dialog.grab_set()

        dialog.update_idletasks()
        main_x = self.root.winfo_rootx()
        main_y = self.root.winfo_rooty()
        main_w = self.root.winfo_width()
        main_h = self.root.winfo_height()
        dlg_w = dialog.winfo_width()
        dlg_h = dialog.winfo_height()
        x = main_x + max(0, (main_w - dlg_w) // 2)
        y = main_y + max(0, (main_h - dlg_h) // 2)
        dialog.geometry(f"+{x}+{y}")

        wrapper = ttk.Frame(dialog)
        wrapper.pack(fill="both", expand=True, padx=10, pady=(10, 4))

        seen: set[str] = set()
        dup_raw: set[str] = set()
        invalid_gtin = 0
        gtin_counts: dict[str, int] = {}
        for mc in codes:
            raw_str = full_code_str(mc)
            if raw_str in seen:
                dup_raw.add(raw_str)
            else:
                seen.add(raw_str)
            if not gtin_check_digit_is_valid(mc.gtin):
                invalid_gtin += 1
            gtin_counts[mc.gtin] = gtin_counts.get(mc.gtin, 0) + 1
        summary_text = (
            f"Кодов: {len(codes)}"
            f"  ·  уникальных: {len(seen)}"
            f"  ·  ошибок GTIN: {invalid_gtin}"
            f"  ·  дублей: {len(dup_raw)}"
        )
        ttk.Label(wrapper, text=summary_text, style="TLabel").pack(fill="x", pady=(0, 6))

        # Treeview вместо тысяч отдельных виджетов: на больших партиях
        # (5–10 тыс. кодов) окно открывается мгновенно и не подвешивает Tk.
        tree = ttk.Treeview(
            wrapper, columns=("code", "qty", "status"),
            show="headings", selectmode="extended",
        )
        tree.heading("code", text="Код маркировки")
        tree.heading("qty", text="×")
        tree.heading("status", text="Статус")
        tree.column("code", width=560, anchor="w")
        tree.column("qty", width=50, anchor="center", stretch=False)
        tree.column("status", width=130, anchor="w", stretch=False)
        vsb = ttk.Scrollbar(wrapper, orient="vertical", command=tree.yview)
        tree.configure(yscrollcommand=vsb.set)
        tree.pack(side="left", fill="both", expand=True)
        vsb.pack(side="right", fill="y")

        tree.tag_configure("ok", foreground="#2CA847")
        tree.tag_configure("dup", foreground="#b8860b")
        tree.tag_configure("bad", foreground="#d33")

        for mc in codes:
            raw_str = full_code_str(mc)
            is_valid = gtin_check_digit_is_valid(mc.gtin)
            is_dup = raw_str in dup_raw
            qty = gtin_counts.get(mc.gtin, 0)
            status_text = "Ошибка GTIN" if not is_valid else ("Дубль" if is_dup else "OK")
            tag = "bad" if not is_valid else ("dup" if is_dup else "ok")
            tree.insert("", "end",
                        values=(display_mc(mc), qty, status_text), tags=(tag,))

        def _code_text(item: str) -> str:
            return str(tree.item(item, "values")[0])

        def copy_selected(_event=None) -> None:
            selection = tree.selection()
            if not selection:
                return
            data = "\n".join(_code_text(item) for item in selection)
            self.root.clipboard_clear()
            self.root.clipboard_append(data)
            self.status_var.set("Код скопирован")

        tree.bind("<Double-1>", copy_selected)

        buttons = ttk.Frame(dialog)
        buttons.pack(fill="x", padx=10, pady=10)

        def copy_all() -> None:
            data = "\n".join(display_mc(mc) for mc in codes)
            self.root.clipboard_clear()
            self.root.clipboard_append(data)
            self.status_var.set("Все коды скопированы")
            messagebox.showinfo("Готово", "Все коды скопированы в буфер обмена")

        self._rbtn(buttons, text="Копировать выделенное", command=copy_selected,
                   style="Info", padding=(12, 6)).pack(side="left")
        self._rbtn(buttons, text="Скопировать все", command=copy_all,
                   style="Neutral", padding=(12, 6)).pack(side="left", padx=(8, 0))
        self._rbtn(buttons, text="Закрыть", command=dialog.destroy,
                   style="Neutral", padding=(12, 6)).pack(side="left", padx=(8, 0))
        self._theme_dialog(dialog)
        dialog.after(10, lambda: dialog.lift())

    def _update_output_controls(self) -> None:
        merge_csv = self.merge_csv_var.get()
        if merge_csv and not self.combined_output_var.get().strip():
            source_text = self.source_var.get().strip()
            if source_text:
                source = Path(source_text).expanduser()
                if source.exists():
                    self.combined_output_var.set(str(default_combined_output_path(source)))

        enabled = not self.running and merge_csv
        state = "normal" if enabled else "disabled"
        self.output_entry.configure(state=state)
        self.select_output_button.configure(state=state)

    def _start(self) -> None:
        if self.running:
            return

        source_text = self.source_var.get().strip()
        output_text = self.combined_output_var.get().strip()
        merge_csv = self.merge_csv_var.get()
        escape_mode = self.escape_mode_var.get()
        if not source_text:
            messagebox.showerror("Ошибка", "Не выбран PDF-файл или папка")
            return

        source = Path(source_text).expanduser()
        if not self._multi_source_files and not source.exists():
            messagebox.showerror("Ошибка", f"Источник не найден:\n{source}")
            return

        combined_output_path: Path | None = None
        if merge_csv:
            if not output_text:
                messagebox.showerror("Ошибка", "Не указан путь к общему CSV-файлу")
                return
            combined_output_path = Path(output_text).expanduser()
            if combined_output_path.suffix.lower() != ".csv":
                messagebox.showerror("Ошибка", "Путь к общему файлу должен иметь расширение .csv")
                return
            if combined_output_path.exists():
                if not combined_output_path.is_file():
                    messagebox.showerror("Ошибка", f"Путь к общему CSV не является файлом:\n{combined_output_path}")
                    return
                if not messagebox.askyesno(
                    "Перезапись CSV",
                    f"Файл уже существует:\n{combined_output_path}\n\nПерезаписать его?",
                ):
                    return
            try:
                combined_output_path.parent.mkdir(parents=True, exist_ok=True)
            except OSError as exc:
                messagebox.showerror("Ошибка", f"Не удалось создать папку для общего CSV:\n{exc}")
                return

        self._clear_log()
        self.cancel_event.clear()
        self.running = True
        self._set_controls_running(True)
        self.progress.configure(value=0, maximum=1)
        self.status_var.set("Поиск PDF-файлов...")

        if self._multi_source_files:
            source_files = list(self._multi_source_files)
        else:
            source_files = find_pdf_files(source)

        self.worker = threading.Thread(
            target=self._run_batch,
            args=(
                source,
                source_files,
                combined_output_path.resolve() if combined_output_path is not None else None,
                escape_mode,
            ),
            daemon=True,
        )
        self.worker.start()

    def _run_batch(self, source: Path, source_files: list[Path],
                   combined_output_path: Path | None, escape_mode: str) -> None:
        pdf_files = source_files
        if not pdf_files:
            self.events.put(("log", f"PDF-файлы не найдены: {source}\n"))
            self.events.put(("done", (0, 0, False)))
            return

        jobs = allocate_output_paths(pdf_files)
        self.events.put(("maximum", len(jobs)))
        self.events.put(("log", f"Найдено PDF-файлов: {len(jobs)}\n"))
        if combined_output_path is None:
            self.events.put(("log", "CSV сохраняются рядом с исходными PDF.\n\n"))
        else:
            self.events.put(("log", f"Общий CSV: {combined_output_path}\n\n"))
        mode_names = {
            "gs": "Разделитель GS: символ GS (обычный)",
            "1c": "Разделитель GS: для 1С (замена на \\x1d)",
            "ozon": "Разделитель GS: для OZON (замена на \\u001d)",
        }
        self.events.put(("log", mode_names.get(escape_mode, "Разделитель GS") + "\n\n"))
        self.events.put(("log", "Вывод: полный код маркировки\n\n"))

        succeeded = 0
        failed = 0
        cancelled = False
        combined_codes: list[MarkingCode] = []
        all_codes: list[MarkingCode] = []

        for index, (pdf_path, csv_path) in enumerate(jobs, start=1):
            if self.cancel_event.is_set():
                cancelled = True
                break

            self.events.put(
                (
                    "log",
                    f"{'=' * 72}\n[{index}/{len(jobs)}] {pdf_path}\n"
                    + (f"CSV: {csv_path.name}\n" if combined_output_path is None else ""),
                )
            )
            self.events.put(("status", f"Файл {index} из {len(jobs)}"))

            def page_progress(current_page: int, total_pages: int,
                              file_index: int = index, total_files: int = len(jobs)) -> None:
                self.events.put(
                    ("status", f"Файл {file_index}/{total_files}, страница {current_page}/{total_pages}")
                )

            try:
                decoded = decode_pdf(
                    pdf_path,
                    log=lambda message: self.events.put(("log", message)),
                    page_progress=page_progress,
                    cancel_event=self.cancel_event,
                )
                # пустой PDF не должен давать «успешный» пустой CSV
                if not decoded.codes:
                    raise ConversionError(
                        "В PDF не найдено ни одного кода DataMatrix — "
                        "CSV не создан")
                all_codes.extend(decoded.codes)
                if combined_output_path is None:
                    write_codes_csv(
                        csv_path, list(decoded.codes),
                        escape_csv=False, escape_mode=escape_mode,
                    )
                    self.events.put(("generated", str(csv_path)))
                else:
                    combined_codes.extend(decoded.codes)
                self.events.put(
                    (
                        "log",
                        f"Decoded: {decoded.code_count}\n"
                        f"Unique codes: {decoded.unique_code_count}\n"
                        f"GTIN counts: {decoded.gtins}\n",
                    )
                )
            except ConversionCancelled:
                cancelled = True
                self.events.put(("log", "\nКонвертация остановлена пользователем.\n"))
                break
            except ConversionError as exc:
                failed += 1
                self.events.put(("log", f"ERROR: {exc}\nРезультат: ошибка\n\n"))
            except Exception as exc:
                failed += 1
                self.events.put(("log", f"UNEXPECTED ERROR: {exc}\nРезультат: ошибка\n\n"))
            else:
                succeeded += 1
                self.events.put(("log", "Результат: успешно\n\n"))
                if combined_output_path is None:
                    self.last_output_dir = str(csv_path.parent)
                self._log_op(
                    f"Декодирован PDF: {pdf_path} -> {csv_path} "
                    f"(кодов: {decoded.code_count}, уникальных: {decoded.unique_code_count})"
                )

            self.events.put(("progress", index))

        if combined_output_path is not None and not cancelled and succeeded:
            try:
                write_codes_csv(
                    combined_output_path, combined_codes,
                    escape_csv=False, escape_mode=escape_mode,
                )
            except Exception as exc:
                failed += succeeded
                succeeded = 0
                self.events.put(("log", f"ERROR: не удалось записать общий CSV: {exc}\nРезультат: ошибка\n"))
            else:
                self.last_output_dir = str(combined_output_path.parent)
                self.events.put(
                    ("log", f"Общий CSV записан: {combined_output_path}\nВсего кодов: {len(combined_codes)}\n")
                )
                self.events.put(("generated", str(combined_output_path)))
        elif combined_output_path is not None and cancelled:
            self.events.put(("log", "Общий CSV не записан из-за остановки.\n"))

        self._last_codes = all_codes
        self.events.put(("done", (succeeded, failed, cancelled)))

    def _stop(self) -> None:
        if not self.running:
            return
        self.cancel_event.set()
        self.status_var.set("Остановка...")
        self.stop_button.configure(state="disabled")

    def _drain_events(self) -> None:
        try:
            while True:
                event_type, payload = self.events.get_nowait()
                if event_type == "log":
                    self._append_log(str(payload))
                    self._global_log(str(payload).rstrip())
                elif event_type == "maximum":
                    self.progress.configure(maximum=int(payload), value=0)
                elif event_type == "progress":
                    self.progress.configure(value=int(payload))
                elif event_type == "status":
                    self.status_var.set(str(payload))
                elif event_type == "done":
                    succeeded, failed, cancelled = payload  # type: ignore[misc]
                    self._finish(int(succeeded), int(failed), bool(cancelled))
                elif event_type == "preview_draw":
                    combined, total = payload  # type: ignore[misc]
                    # отрисовываем в главном потоке и снимаем блокировку
                    self._preview_busy = False
                    # не перерисовываем канвас, если страница с предпросмотром
                    # не видна — иначе переключение вкладок выглядит как
                    # «пересборка на глазах» (фоновый поток дорисовывает скрытую
                    # страницу)
                    try:
                        if not self._page_is_visible("Этикетки DataMatrix"):
                            self.dm_status_var.set(f"Показано этикеток: {total}")
                            continue
                    except Exception:
                        pass
                    try:
                        self._draw_preview(combined, total)
                    except Exception as exc:  # pragma: no cover
                        messagebox.showerror("Ошибка", str(exc))
                        self.dm_status_var.set("Ошибка")
                elif event_type == "preview_error":
                    # отрисовка завершилась ошибкой — снимаем блокировку и сообщаем
                    self._preview_busy = False
                    self._global_log(f"Ошибка предпросмотра: {payload}")
                    messagebox.showerror("Ошибка", str(payload))
                    self.dm_status_var.set("Ошибка")
                elif event_type == "feedback_status":
                    if getattr(self, "_feedback_status_var", None) is not None:
                        self._feedback_status_var.set(str(payload))
                elif event_type == "feedback_done":
                    if getattr(self, "_feedback_send_button", None) is not None:
                        try:
                            self._feedback_send_button.configure(state="normal")
                        except Exception:
                            pass
                    if getattr(self, "_feedback_status_var", None) is not None:
                        self._feedback_status_var.set(str(payload))
                    messagebox.showinfo("Сообщить об ошибке", str(payload))
                elif event_type == "feedback_error":
                    if getattr(self, "_feedback_send_button", None) is not None:
                        try:
                            self._feedback_send_button.configure(state="normal")
                        except Exception:
                            pass
                    if getattr(self, "_feedback_status_var", None) is not None:
                        self._feedback_status_var.set(str(payload))
                    messagebox.showerror("Сообщить об ошибке", str(payload))
                elif event_type == "live_preview":
                    # не трогаем канвас скрытой страницы — иначе «пересборка»
                    try:
                        if self._page_is_visible("Этикетки DataMatrix"):
                            self._draw_live_image(payload)
                    except Exception:
                        pass
                elif event_type == "et_preview_done":
                    # предпросмотр этикетки EAN-13
                    self._et_preview_busy = False
                    if payload.get("error"):
                        self.et_status_var.set(payload["error"])
                        continue
                    if not self._page_is_visible("Этикетка"):
                        # страница скрыта — не перерисовываем канвас, состояние
                        # обновится при следующем показе через _et_recenter/_et_preview
                        continue
                    png_path = payload.get("png", "")
                    nw, nh = payload.get("sized", (0, 0))
                    try:
                        from PIL import ImageTk
                        img = ImageTk.PhotoImage(file=png_path)
                        self._et_preview_image = img
                        self.et_preview_canvas.delete("all")
                        # центрируем этикетку по центру канваса (anchor=center),
                        # чтобы она не прилипала к левому верхнему углу
                        self.et_preview_canvas.update_idletasks()
                        cw = max(self.et_preview_canvas.winfo_width(), 1)
                        ch = max(self.et_preview_canvas.winfo_height(), 1)
                        self.et_preview_canvas.create_image(
                            cw / 2, ch / 2, image=img, anchor="center",
                            tags="et_label_img")
                        # реальный размер этикетки на экране (1:1 печатный размер)
                        rmw, rmh = payload.get("real_mm", (None, None))
                        if rmw is not None and rmh is not None:
                            try:
                                rw = int(round(rmw * 25.4 / 96.0))
                                rh = int(round(rmh * 25.4 / 96.0))
                                self.et_scale_var.set(
                                    f"Реальный размер: {rmw:g}×{rmh:g} мм "
                                    f"(на экране ≈ {rw}×{rh} px @96dpi)")
                            except Exception:
                                self.et_scale_var.set(
                                    f"Реальный размер: {rmw:g}×{rmh:g} мм")
                        self.et_status_var.set("Предпросмотр готов (1:1)")
                    except Exception as exc:  # pragma: no cover
                        self.et_status_var.set(f"Ошибка предпросмотра: {exc}")
                elif event_type == "generated":
                    self._remember_recent("generated", str(payload))
                elif event_type == "dm_generated":
                    self._handle_dm_generated(payload)  # type: ignore[arg-type]
                elif event_type == "dm_printed":
                    self._handle_dm_printed(payload)  # type: ignore[arg-type]
                elif event_type == "dm_png_exported":
                    self._handle_dm_png_exported(payload)  # type: ignore[arg-type]
                elif event_type == "dm_textlabel_done":
                    self._handle_dm_textlabel_done(payload)  # type: ignore[arg-type]
                elif event_type == "dm_live_insert":
                    self._handle_dm_live_insert(payload)  # type: ignore[arg-type]
                elif event_type == "conv_folder_progress":
                    index, total = payload  # type: ignore[misc]
                    try:
                        self.conv_folder_status.configure(
                            text=f"Обработано {index}/{total}…")
                    except Exception:
                        pass
                elif event_type == "conv_folder_status":
                    try:
                        self.conv_folder_status.configure(text=str(payload))
                    except Exception:
                        pass
                elif event_type == "conv_folder_done":
                    ok_count, fail_count, log_path, folder = payload  # type: ignore[misc]
                    self._conv_folder_running = False
                    messagebox.showinfo(
                        "Конвертер",
                        ("Пакетная конвертация завершена\n"
                         f"Готово: {ok_count}\nОшибок: {fail_count}\n"
                         + (f"Лог ошибок: {log_path}\n" if log_path else "")
                         + f"Папка: {folder}"))
                elif event_type == "conv_folder_error":
                    self._conv_folder_running = False
                    self._global_log(f"Пакетная конвертация: {payload}", "error")
                elif event_type == "update_check_result":
                    manual, result = payload  # type: ignore[misc]
                    if not isinstance(result, dict):
                        continue
                    if result.get("status") == "error":
                        if manual:
                            messagebox.showwarning(
                                "Обновления",
                                result.get("message", "Не удалось проверить обновления."))
                        continue
                    update = result.get("update")
                    if (update is not None and not manual
                            and (getattr(self, "_pending_update_path", None)
                                 or getattr(self, "_update_failed_this_session", False))):
                        # уже есть скачанное обновление или недавний сбой — не
                        # спрашиваем второй раз
                        continue
                    if update is None:
                        if manual:
                            messagebox.showinfo(
                                "Обновления",
                                f"У вас установлена последняя версия (v{APP_VERSION}).")
                        continue
                    self._ask_update(update)
        except queue.Empty:
            pass

        # не перепланируемся после закрытия (root.destroy() уже идёт)
        if getattr(self, "_events_closed", False):
            return
        try:
            self._drain_after_id = self.root.after(100, self._drain_events)
        except Exception:
            pass

    def _stop_drain_events(self) -> None:
        """Отменяет дальнейшее перепланирование _drain_events при закрытии."""
        try:
            if getattr(self, "_drain_after_id", None):
                self.root.after_cancel(self._drain_after_id)
        except Exception:
            pass
        self._drain_after_id = None
        self._events_closed = True

    def _handle_dm_generated(self, data: dict) -> None:
        """Обрабатывает результат генерации PDF (запускается в ГЛАВНОМ потоке).
        Раскрывает все GUI-обновления, журнал и авто-открытие свежего файла,
        которые нельзя было делать из фонового потока генерации."""
        pages = int(data.get("pages", 0))
        err = str(data.get("err", "") or "")
        actual = data.get("save_path", "")
        out_path = data.get("out_path", "")
        total_codes = int(data.get("total_codes", 0))
        duration = data.get("duration_sec")
        diag = data.get("diag")

        self._last_generated_pages = pages

        self._generating = False
        self._close_progress_dialog()
        self.dm_progress.configure(value=100)
        self.dm_progress_label.configure(text="Готово")
        self.dm_generate_button.configure(state="normal")

        if diag is not None:
            self._append_log(f"[diag] {diag}\n")

        if pages > 0:
            self._last_generated_pdf = actual
            self._remember_recent("generated", actual)
            # сразу открываем свежий PDF в главном потоке (root.after здесь
            # допустим — мы в главном потоке)
            self.root.after(200, lambda p=actual: _safe_startfile(str(p)))

        if err and pages == 0:
            messagebox.showerror("Ошибка", err)
            self.dm_status_var.set("Ошибка")
            self._log_op(f"Генерация PDF не удалась: {err}")
            return

        self.last_output_dir = str(Path(out_path).parent) if out_path else self.last_output_dir
        if duration is not None:
            self._log_op(
                f"Генерация PDF заняла {duration:.1f} сек ({total_codes} кодов)"
            )
        self._log_op(
            f"Сгенерирован PDF: {actual or out_path} "
            f"(страниц: {pages} из {total_codes})"
        )
        if err:
            self.dm_status_var.set(f"Готово: {pages} из {total_codes} (часть пропущена)")
            self._append_log(f"Создан PDF: {out_path}\n  Страниц: {pages}\n")
            # предупреждение про копию/пропуск — только в журнал, без окна
            self._append_log(err + "\n")
        else:
            self.dm_status_var.set(f"Готово: {pages} из {total_codes}")
            self._append_log(f"Создан PDF: {actual}\n  Страниц: {pages}\n")
            # проверка: сгенерированных этикеток/страниц меньше числа кодов в CSV
            if total_codes and pages < total_codes:
                self._log_op(
                    "ВНИМАНИЕ: страниц PDF меньше числа кодов в CSV "
                    f"({pages} страниц из {total_codes} кодов) — проверьте CSV."
                )
                messagebox.showwarning(
                    "Расхождение",
                    f"Сгенерировано страниц: {pages}, а кодов в CSV: {total_codes}.\n"
                    "Возможно, часть кодов пропущена — проверьте журнал.",
                )

    def _handle_dm_printed(self, data: dict) -> None:
        """Обрабатывает результат подготовки PDF к печати (главный поток)."""
        from converter import print_pdf_windows

        pages = int(data.get("pages", 0))
        err = str(data.get("err", "") or "")
        tmp_pdf = data.get("save_path") or data.get("tmp_pdf", "")
        duration = data.get("duration_sec")

        self._generating = False
        self._last_generated_pages = pages
        self.dm_print_button.configure(state="normal")

        if err and pages == 0:
            messagebox.showerror("Ошибка", err)
            return

        if err:
            messagebox.showwarning("Предупреждение", err)

        perr = print_pdf_windows(Path(tmp_pdf))
        if perr:
            messagebox.showerror("Ошибка", perr)
            self._log_op(f"Печать не запущена: {perr}")
        else:
            if duration is not None:
                self._log_op(
                    f"Подготовка PDF к печати заняла {duration:.1f} сек ({pages} этикеток)"
                )
            self._log_op(f"Отправлено на печать: {pages} этикеток")
            self.dm_status_var.set(f"Печать открыта: {pages} этикеток")

    def _handle_dm_png_exported(self, data: dict) -> None:
        """Обрабатывает результат экспорта этикеток в PNG (главный поток)."""
        saved = int(data.get("saved", 0))
        err = str(data.get("err", "") or "")
        total_codes = int(data.get("total_codes", 0))
        out_dir = str(data.get("out_dir", ""))
        duration = data.get("duration_sec")

        self.dm_exportpng_button.configure(state="normal")
        self._generating = False
        self._close_progress_dialog()

        if err:
            messagebox.showerror("Ошибка", err)
            self._log_op(f"Экспорт PNG не удался: {err}")
        else:
            if duration is not None:
                self._log_op(
                    f"Экспорт PNG занял {duration:.1f} сек ({total_codes} кодов)"
                )
            if out_dir:
                self._remember_recent("generated", out_dir)
            self._log_op(f"Экспорт PNG: сохранено {saved} из {total_codes} в {out_dir}")
            messagebox.showinfo(
                "Экспорт завершён",
                f"Сохранено этикеток: {saved} из {total_codes}\nв папку:\n{out_dir}",
            )
            self.dm_status_var.set(f"Экспорт: {saved} из {total_codes}")

    def _handle_dm_live_insert(self, payload) -> None:
        """Вставляет готовый DataMatrix в живой макет (главный поток).
        PhotoImage создаётся здесь, в главном потоке — так допустимо."""
        from PIL import ImageTk

        img, x, y = payload
        canvas = getattr(self, "dm_live_canvas", None)
        if canvas is None or img is None:
            return
        try:
            photo = ImageTk.PhotoImage(img)
            if not hasattr(self, "_live_photo"):
                self._live_photo = None
            self._live_photo = photo
            canvas.create_image(int(x), int(y), image=photo, anchor="nw")
        except Exception:
            pass

    def _finish(self, succeeded: int, failed: int, cancelled: bool) -> None:
        self.running = False
        self._set_controls_running(False)
        if cancelled:
            status = f"Остановлено. Успешно: {succeeded}, ошибок: {failed}"
        else:
            status = f"Готово. Успешно: {succeeded}, ошибок: {failed}"
        self.status_var.set(status)
        if cancelled:
            level = "info"
        elif failed:
            level = "error"
        else:
            level = "ok"
        self._append_log(f"\n{status}\n", level)
        self._show_conversion_report(succeeded, failed, cancelled)

    def _show_conversion_report(self, succeeded: int, failed: int,
                                cancelled: bool) -> None:
        """Итоговое окно конвертации: сколько файлов обработано, сколько
        кодов декодировано и куда сохранён результат."""
        codes = list(getattr(self, "_last_codes", []) or [])
        total = len(codes)
        try:
            unique = len({full_code_str(c) for c in codes})
        except Exception:
            unique = 0
        out_dir = getattr(self, "last_output_dir", "") or ""
        title = "Конвертация остановлена" if cancelled else "Конвертация завершена"

        dlg = tk.Toplevel(self.root)
        self._add_dialog_logo(dlg)
        dlg.title(title)
        dlg.transient(self.root)
        dlg.resizable(False, False)
        body = ttk.Frame(dlg, padding=18)
        body.pack(fill="both", expand=True)
        ttk.Label(body, text=title,
                  font=("Segoe UI", 11, "bold")).pack(anchor="w")
        rows = [
            ("Файлов обработано", str(succeeded + failed)),
            ("Успешно", str(succeeded)),
            ("С ошибками", str(failed)),
            ("Кодов декодировано",
             f"{total} (уникальных: {unique})" if total else "0"),
        ]
        grid = ttk.Frame(body)
        grid.pack(anchor="w", pady=(10, 0))
        for r, (label, value) in enumerate(rows):
            ttk.Label(grid, text=label + ":").grid(
                row=r, column=0, sticky="w", padx=(0, 12), pady=1)
            ttk.Label(grid, text=value).grid(row=r, column=1, sticky="w", pady=1)
        if out_dir:
            ttk.Label(body, text=f"Куда сохранено: {out_dir}",
                      foreground="#5a5a5a", wraplength=460,
                      justify="left").pack(anchor="w", pady=(8, 0))
        btns = ttk.Frame(body)
        btns.pack(pady=(14, 0))

        def open_folder() -> None:
            try:
                os.startfile(out_dir)  # type: ignore[attr-defined]
            except Exception:
                pass
            dlg.destroy()

        if out_dir and Path(out_dir).is_dir():
            ttk.Button(btns, text="Открыть папку",
                       command=open_folder).pack(side="left", padx=4)
        ttk.Button(btns, text="ОК", command=dlg.destroy).pack(side="left", padx=4)
        _center_window_over(dlg, self.root)
        try:
            dlg.grab_set()
        except Exception:
            pass

    def _set_controls_running(self, running: bool) -> None:
        normal_state = "disabled" if running else "normal"
        for widget in (
            self.source_entry,
            self.select_file_button,
            self.select_folder_button,
            self.merge_csv_check,
            self.escape_gs_radio,
            self.escape_1c_radio,
            self.escape_ozon_radio,
            self.start_button,
            self.excel_button,
        ):
            widget.configure(state=normal_state)
        self._update_output_controls()
        self.stop_button.configure(state="normal" if running else "disabled")

    def _append_log(self, text: str, level: str = "info") -> None:
        # внутренний журнал вкладки убран — всё идёт в общий «Журнал»
        self._global_log(str(text).rstrip(), level)

    def _clear_log(self) -> None:
        # внутренний журнал вкладки убран — очищаем общий «Журнал»
        self._clear_global_log()

    def _log_op(self, message: str) -> None:
        """Пишет строку операции с меткой времени в файл журнала и в
        отдельную вкладку «Журнал» (общий лог событий программы)."""
        import datetime
        try:
            stamp = datetime.datetime.now().strftime("%Y-%m-%d %H:%M:%S")
            log_file = log_file_path()
            line = f"[{stamp}] {message}\n"
            with open(log_file, "a", encoding="utf-8") as fh:
                fh.write(line)
        except OSError:
            pass
        self._global_log(f"[{stamp}] {message}")

    def _global_log(self, message: str, level: str = "info") -> None:
        """Пишет строку в отдельную вкладку «Журнал» (общий лог событий).

        level: "ok" — успешная операция (зелёный), "error" — ошибка (красный),
        "info" — нейтральное сообщение (серый). Безопасен: вызывается из
        главного потока (Tk-виджет)."""
        log = getattr(self, "global_log", None)
        if log is None:
            return
        tag = {"ok": "log_ok", "error": "log_error"}.get(level, "log_info")
        try:
            log.configure(state="normal")
            log.insert("end", message + "\n", tag)
            log.see("end")   # автоскролл вниз
            log.configure(state="disabled")
        except tk.TclError:
            pass

    def _install_messagebox_log_hook(self) -> None:
        """Перехватывает showinfo/showwarning/showerror, чтобы каждое
        сообщение автоматически попадало и во вкладку «Журнал»."""
        if getattr(self, "_mb_hook_done", False):
            return
        self._mb_hook_done = True
        import tkinter.messagebox as _mb
        app = self

        def _wrap(fn, kind: str):
            def wrapped(*args, **kwargs):
                title = ""
                text = ""
                strs = [a for a in args if isinstance(a, str)]
                if strs:
                    title = strs[0]
                    text = strs[-1] if len(strs) > 1 else ""
                if not text and "message" in kwargs:
                    text = kwargs["message"]
                if not title and "title" in kwargs:
                    title = kwargs["title"]
                if text:
                    try:
                        lvl = "error" if kind in ("Ошибка", "Внимание") else "info"
                        app._global_log(f"[{kind}] {title}: {text}", lvl)
                    except Exception:
                        pass
                return fn(*args, **kwargs)
            return wrapped

        _mb.showinfo = _wrap(_mb.showinfo, "Инфо")
        _mb.showwarning = _wrap(_mb.showwarning, "Внимание")
        _mb.showerror = _wrap(_mb.showerror, "Ошибка")

    def _clear_global_log(self) -> None:
        """Очищает содержимое вкладки «Журнал»."""
        log = getattr(self, "global_log", None)
        if log is None:
            return
        try:
            log.configure(state="normal")
            log.delete("1.0", "end")
            log.configure(state="disabled")
        except tk.TclError:
            pass

    def _refresh_profiles_combo(self) -> None:
        """Обновляет список шаблонов в выпадающем списке."""
        if not hasattr(self, "dm_profiles_combo"):
            return
        names = list(self._profiles.keys())
        self.dm_profiles_combo.configure(values=names)
        if self.dm_profile_name_var.get() not in names:
            self.dm_profile_name_var.set("")
        # подменю шаблонов в «Инструменты» держим актуальным
        self._refresh_tools_profiles_menu()

    def _collect_profile(self) -> dict:
        """Собирает текущие настройки этикетки в dict для шаблона."""
        return {
            "label_size": self.dm_label_size_var.get(),
            "code_pos": self.dm_code_pos_var.get(),
            "group": self.dm_group_var.get(),
            "show_date": bool(self.dm_show_date_var.get()),
            "show_expiry": bool(self.dm_show_expiry_var.get()),
            "show_batch": bool(self.dm_show_batch_var.get()),
            "show_code": bool(self.dm_show_code_var.get()),
            "show_short": bool(self.dm_show_short_var.get()),
            "name": self.dm_name_var.get(),
            "date": self.dm_date_var.get(),
            "expiry": self.dm_expiry_var.get(),
            "date_format": self.dm_date_format_var.get(),
            "expiry_format": self.dm_expiry_format_var.get(),
            "batch": self.dm_batch_var.get(),
            "bold_name": bool(self.dm_bold_name_var.get()),
            "bold_date": bool(self.dm_bold_date_var.get()),
            "bold_expiry": bool(self.dm_bold_expiry_var.get()),
            "bold_batch": bool(self.dm_bold_batch_var.get()),
            "bold_code": bool(self.dm_bold_code_var.get()),
            "size_name": self.dm_size_name_var.get(),
            "size_date": self.dm_size_date_var.get(),
            "size_expiry": self.dm_size_expiry_var.get(),
            "size_batch": self.dm_size_batch_var.get(),
            "size_code": self.dm_size_code_var.get(),
        }

    def _apply_profile(self, profile: dict) -> None:
        """Применяет словарь настроек шаблона к полям формы."""
        if not isinstance(profile, dict):
            return
        mapping = {
            "label_size": (self.dm_label_size_var, str),
            "code_pos": (self.dm_code_pos_var, str),
            "group": (self.dm_group_var, str),
            "name": (self.dm_name_var, str),
            "date": (self.dm_date_var, str),
            "expiry": (self.dm_expiry_var, str),
            "batch": (self.dm_batch_var, str),
            "size_name": (self.dm_size_name_var, str),
            "size_date": (self.dm_size_date_var, str),
            "size_expiry": (self.dm_size_expiry_var, str),
            "size_batch": (self.dm_size_batch_var, str),
            "size_code": (self.dm_size_code_var, str),
            "date_format": (self.dm_date_format_var, str),
            "expiry_format": (self.dm_expiry_format_var, str),
        }
        for key, (var, caster) in mapping.items():
            if key in profile and isinstance(profile[key], str):
                try:
                    var.set(caster(profile[key]))
                except Exception:
                    pass
        bool_map = {
            "show_date": self.dm_show_date_var,
            "show_expiry": self.dm_show_expiry_var,
            "show_batch": self.dm_show_batch_var,
            "show_code": self.dm_show_code_var,
            "show_short": self.dm_show_short_var,
            "bold_name": self.dm_bold_name_var,
            "bold_date": self.dm_bold_date_var,
            "bold_expiry": self.dm_bold_expiry_var,
            "bold_batch": self.dm_bold_batch_var,
            "bold_code": self.dm_bold_code_var,
        }
        for key, var in bool_map.items():
            if key in profile:
                try:
                    var.set(bool(profile[key]))
                except Exception:
                    pass
        # корректируем список размеров под группу
        group = self.dm_group_var.get()
        sizes = self._sizes_for_group(group)
        if hasattr(self, "dm_size_combo"):
            self.dm_size_combo.configure(values=sizes)
        if self.dm_label_size_var.get() not in sizes:
            self.dm_label_size_var.set(sizes[0] if sizes else "58 × 40")
        # укороченный код временно отключён
        self.dm_show_short_var.set(False)
        self._update_live_mock()

    def _refresh_tools_profiles_menu(self) -> None:
        """Заполняет подменю «Шаблоны (применить)» сохранёнными шаблонами."""
        menu = getattr(self, "_tools_profiles_menu", None)
        if menu is None:
            return
        try:
            menu.delete(0, "end")
        except Exception:
            return
        names = list(self._profiles.keys())
        if not names:
            menu.add_command(label="(нет сохранённых)", state="disabled")
            return
        for name in names:
            menu.add_command(
                label=name,
                command=lambda n=name: self._apply_profile_by_name(n),
            )

    def _apply_profile_by_name(self, name: str) -> None:
        """Применяет шаблон по имени (из меню или выпадающего списка)."""
        profile = self._profiles.get(name)
        if not profile:
            return
        self._apply_profile(profile)
        self.dm_profile_name_var.set(name)
        self.dm_status_var.set(f"Загружен шаблон: {name}")
        self._log_op(f"Загружен шаблон этикеток: {name}")

    def _apply_selected_profile(self, _event=None) -> None:
        """Применяет шаблон, выбранный из выпадающего списка."""
        name = self.dm_profile_name_var.get()
        profile = self._profiles.get(name)
        if profile:
            self._apply_profile(profile)
            self.dm_status_var.set(f"Загружен шаблон: {name}")
            self._log_op(f"Загружен шаблон этикеток: {name}")

    def _save_profile_dialog(self) -> None:
        """Сохраняет текущие настройки как шаблон этикетки."""
        if not hasattr(self, "dm_profiles_combo"):
            return
        name = self.dm_profile_name_var.get().strip()
        if not name:
            from tkinter import simpledialog

            name = simpledialog.askstring(
                "Сохранить шаблон",
                "Введите имя шаблона:",
                parent=self.root,
            )
            if not name:
                return
            name = name.strip()
            if not name:
                return
        self._profiles[name] = self._collect_profile()
        self._refresh_profiles_combo()
        self.dm_profile_name_var.set(name)
        self.dm_status_var.set(f"Шаблон сохранён: {name}")
        self._log_op(f"Сохранён шаблон этикеток: {name}")
        self._save_config()

    def _load_profile_dialog(self) -> None:
        """Загружает сохранённый шаблон этикетки."""
        if not hasattr(self, "dm_profiles_combo"):
            return
        names = list(self._profiles.keys())
        if not names:
            messagebox.showinfo("Шаблоны", "Сохранённых шаблонов пока нет.")
            return
        from tkinter import simpledialog

        picked = simpledialog.askstring(
            "Загрузить шаблон",
            "Введите имя шаблона:\n\n" + "\n".join(names),
            parent=self.root,
        )
        if not picked:
            return
        picked = picked.strip()
        profile = self._profiles.get(picked)
        if profile is None:
            # пробуем нечёткое совпадение по подстроке
            for n in names:
                if picked.lower() in n.lower():
                    profile = self._profiles[n]
                    picked = n
                    break
        if profile is None:
            messagebox.showerror("Ошибка", f"Шаблон не найден:\n{picked}")
            return
        self._apply_profile(profile)
        self.dm_profile_name_var.set(picked)
        self.dm_status_var.set(f"Загружен шаблон: {picked}")
        self._log_op(f"Загружен шаблон этикеток: {picked}")

    def _backup_config_for_update(self) -> None:
        """Делает копию конфига и ключа шифрования перед самообновлением.

        Копии кладутся в отдельную папку _backup рядом с конфигом: при сбое
        обновления настройки, шаблоны и секреты (токен MAX) не потеряются.
        """
        import shutil
        import datetime
        stamp = datetime.datetime.now().strftime("%Y%m%d_%H%M%S")
        src_cfg = config_path()
        src_key = src_cfg.with_name("DCTools_config.key")
        try:
            from secret_obfuscator import KEY_NAME as _SO_KEY_NAME
            src_key = src_cfg.with_name(_SO_KEY_NAME)
        except Exception:
            src_key = src_cfg.with_name("DCTools_config.key")
        backup_dir = src_cfg.parent / "_backup"
        try:
            backup_dir.mkdir(parents=True, exist_ok=True)
            if src_cfg.is_file():
                shutil.copy2(str(src_cfg), str(backup_dir / f"{src_cfg.stem}.{stamp}{src_cfg.suffix}"))
            if src_key.is_file():
                shutil.copy2(str(src_key), str(backup_dir / f"{src_key.stem}.{stamp}{src_key.suffix}"))
        except Exception:
            pass

    def _backup_config(self, cfg: Path) -> None:
        """Делает резервную копию файла конфига рядом с ним (один раз за запуск).

        Копирование выполняется не чаще одного раза на запуск приложения,
        чтобы не плодить сотни копий при частых сохранениях конфига.
        """
        if getattr(self, "_config_backed_up", False):
            return
        self._config_backed_up = True
        try:
            if not cfg.is_file():
                return
            import shutil
            import datetime
            stamp = datetime.datetime.now().strftime("%Y%m%d_%H%M%S")
            backup = cfg.with_name(f"{cfg.stem}.backup.{stamp}{cfg.suffix}")
            shutil.copy2(str(cfg), str(backup))
        except Exception:
            pass

    def _archive_log_if_large(self, max_bytes: int = 1_000_000) -> None:
        """Архивирует файл журнала, если он вырос больше max_bytes.

        Переименовывает DCTools_log.txt в DCTools_log.old.txt
        (однократно за запуск), не давая журналу разрастаться вечно.
        """
        if getattr(self, "_log_rotated", False):
            return
        self._log_rotated = True
        try:
            log_file = log_file_path()
            if not log_file.is_file():
                return
            if log_file.stat().st_size < max_bytes:
                return
            import datetime
            old = log_file.with_name("DCTools_log.old.txt")
            if old.exists():
                try:
                    old.unlink()
                except OSError:
                    pass
            log_file.rename(old)
        except Exception:
            pass

    def _obfuscate_secret(self, value: str) -> str:
        """Шифрует секрет перед записью в конфиг (если ключ получен)."""
        if not self._secret_key or not value:
            return value
        try:
            return encrypt_secret(self._secret_key, value)
        except Exception:
            return value

    def _deobfuscate_secret(self, value: str) -> str:
        """Расшифровывает секрет из конфига (если ключ получен).

        Старые открытые значения и повреждённые строки возвращаются как есть.
        """
        if not self._secret_key or not value:
            return value
        try:
            return decrypt_secret(self._secret_key, value)
        except Exception:
            return value

    def _load_config(self) -> None:
        cfg = config_path()
        self._backup_config(cfg)
        try:
            with open(cfg, "r", encoding="utf-8") as fh:
                data = json.load(fh)
        except (OSError, ValueError):
            return
        if not isinstance(data, dict):
            return

        # Восстанавливаем размер/позицию окна (и развёрнутое состояние).
        saved_geometry = data.get("window_geometry")
        if isinstance(saved_geometry, str) and saved_geometry:
            try:
                import re as _re
                if _re.fullmatch(r"\d+x\d+[+-]-?\d+[+-]-?\d+", saved_geometry):
                    self._saved_geometry = saved_geometry
                    self.root.geometry(saved_geometry)
                    # размер выбран пользователем — авто-подгонка не должна
                    # перезаписывать его при старте
                    self._geometry_restored = True
            except Exception:
                pass
        if data.get("window_zoomed"):
            try:
                self.root.state("zoomed")
            except Exception:
                pass

        saved_last_dir = data.get("last_dir")
        if isinstance(saved_last_dir, str) and saved_last_dir:
            self.last_dir = saved_last_dir
        saved_last_dir = data.get("last_output_dir")
        if isinstance(saved_last_dir, str) and saved_last_dir:
            self.last_output_dir = saved_last_dir
        saved_recent = data.get("recent_files")
        if isinstance(saved_recent, list):
            self.recent_files = [p for p in saved_recent
                                 if isinstance(p, str) and p]
        try:
            self.dark_var.set(bool(data.get("dark_mode", False)))
            self.auto_theme_var.set(bool(data.get("auto_theme", False)))
        except Exception:
            pass
        try:
            saved_theme = data.get("theme")
            if saved_theme in DESIGN_THEMES:
                self.theme_key = saved_theme
                # Тёмный режим восстанавливаем из dark_mode: тема лишь может
                # требовать его сама, а не сбрасывать выбор пользователя.
                if DESIGN_THEMES[saved_theme].get("dark"):
                    self.dark_var.set(True)
        except Exception:
            pass
        try:
            saved_mode = data.get("escape_mode")
            if isinstance(saved_mode, str) and saved_mode in ("gs", "1c", "ozon"):
                self.escape_mode_var.set(saved_mode)
        except Exception:
            pass
        try:
            self.merge_csv_var.set(bool(data.get("merge_csv", False)))
        except Exception:
            pass
        # отложенное обновление: путь к скачанному файлу и его версия
        try:
            pending = data.get("pending_update")
            if isinstance(pending, str) and pending:
                self._pending_update_path = pending
            pver = data.get("pending_update_version")
            if isinstance(pver, str):
                self._pending_update_version = pver
            purl = data.get("pending_update_url")
            if isinstance(purl, str):
                self._pending_update_url = purl
        except Exception:
            pass
        # буфер последних файлов
        for key in ("recent_loaded", "recent_generated"):
            value = data.get(key)
            if isinstance(value, list):
                setattr(self, key,
                        [p for p in value if isinstance(p, str) and p][:10])

        # выбор сканера (сохраняем между запусками)
        try:
            smode = data.get("scanner_mode")
            if smode in ("keyboard", "com"):
                self.scanner_mode_var.set(smode)
        except Exception:
            pass
        try:
            sport = data.get("scanner_port")
            if isinstance(sport, str) and sport:
                self.scanner_port_var.set(sport)
        except Exception:
            pass

        # настройки вкладки CSV -> DataMatrix
        try:
            if isinstance(data.get("dm_label_size"), str):
                self.dm_label_size_var.set(data["dm_label_size"])
        except Exception:
            pass
        try:
            if isinstance(data.get("dm_group"), str):
                self.dm_group_var.set(data["dm_group"])
        except Exception:
            pass
        for key, attr in (
            ("dm_show_date", "dm_show_date_var"),
            ("dm_show_expiry", "dm_show_expiry_var"),
            ("dm_show_batch", "dm_show_batch_var"),
            ("dm_show_code", "dm_show_code_var"),
            ("dm_show_short", "dm_show_short_var"),
        ):
            try:
                if key in data:
                    getattr(self, attr).set(bool(data[key]))
            except Exception:
                pass

        # жирность и размеры шрифтов
        for plain_key, var_name in (
            ("dm_bold_name", "dm_bold_name_var"),
            ("dm_bold_date", "dm_bold_date_var"),
            ("dm_bold_expiry", "dm_bold_expiry_var"),
            ("dm_bold_batch", "dm_bold_batch_var"),
            ("dm_bold_code", "dm_bold_code_var"),
        ):
            try:
                if plain_key in data:
                    getattr(self, var_name).set(bool(data[plain_key]))
            except Exception:
                pass
        for plain_key, var_name in (
            ("dm_size_name", "dm_size_name_var"),
            ("dm_size_date", "dm_size_date_var"),
            ("dm_size_expiry", "dm_size_expiry_var"),
            ("dm_size_batch", "dm_size_batch_var"),
            ("dm_size_code", "dm_size_code_var"),
        ):
            try:
                if isinstance(data.get(plain_key), str):
                    getattr(self, var_name).set(data[plain_key])
            except Exception:
                pass

        # формат дат производства и срока годности
        for plain_key, var_name in (
            ("dm_date_format", "dm_date_format_var"),
            ("dm_expiry_format", "dm_expiry_format_var"),
        ):
            try:
                val = data.get(plain_key)
                if val in self.DATE_FORMATS:
                    getattr(self, var_name).set(val)
            except Exception:
                pass

        # сохранённые шаблоны этикеток
        saved_profiles = data.get("profiles")
        if isinstance(saved_profiles, dict):
            self._profiles = {
                str(name): dict(profile)
                for name, profile in saved_profiles.items()
                if isinstance(profile, dict)
            }
        # укороченный код временно отключён — не включаем из конфига
        self.dm_show_short_var.set(False)

        # Секреты отчётности (MAX): читаем и расшифровываем. В конфиге они
        # хранятся обфусцированными (enc:v1:...), старые открытые значения
        # тоже проходят (decrypt_secret возвращает как есть).
        self._secrets_need_resave = False
        try:
            token = data.get("max_token")
            if isinstance(token, str):
                if token.startswith("enc:v1:"):
                    self.max_token_var.set(self._deobfuscate_secret(token))
                else:
                    # старый открытый формат — пересохраним зашифрованным
                    self.max_token_var.set(token)
                    self._secrets_need_resave = True
            user_id = data.get("max_user_id")
            if isinstance(user_id, str):
                if user_id.startswith("enc:v1:"):
                    self.max_user_id_var.set(self._deobfuscate_secret(user_id))
                else:
                    self.max_user_id_var.set(user_id)
                    self._secrets_need_resave = True
            srv = data.get("feedback_server_url")
            if isinstance(srv, str):
                self.feedback_server_url_var.set(srv)
            srv_key = data.get("feedback_server_key")
            if isinstance(srv_key, str):
                if srv_key.startswith("enc:v1:"):
                    self.feedback_server_key_var.set(self._deobfuscate_secret(srv_key))
                else:
                    self.feedback_server_key_var.set(srv_key)
                    self._secrets_need_resave = True
        except Exception:
            pass

    def _save_config(self) -> None:
        cfg = config_path()
        data = {
            "window_geometry": self.root.geometry(),
            "window_zoomed": self.root.state() == "zoomed",
            "last_output_dir": self.last_output_dir or "",
            "last_dir": self.last_dir or "",
            "recent_files": list(self.recent_files),
            "dark_mode": bool(self.dark_var.get()),
            "auto_theme": bool(self.auto_theme_var.get()),
            "theme": self.theme_key,
            "escape_mode": self.escape_mode_var.get(),
            "merge_csv": bool(self.merge_csv_var.get()),
            "dm_label_size": self.dm_label_size_var.get(),
            "dm_code_pos": self.dm_code_pos_var.get(),
            "dm_group": self.dm_group_var.get(),
            "dm_show_date": bool(self.dm_show_date_var.get()),
            "dm_show_expiry": bool(self.dm_show_expiry_var.get()),
            "dm_show_batch": bool(self.dm_show_batch_var.get()),
            "dm_show_code": bool(self.dm_show_code_var.get()),
            "dm_show_short": bool(self.dm_show_short_var.get()),
            "dm_bold_name": bool(self.dm_bold_name_var.get()),
            "dm_bold_date": bool(self.dm_bold_date_var.get()),
            "dm_bold_expiry": bool(self.dm_bold_expiry_var.get()),
            "dm_bold_batch": bool(self.dm_bold_batch_var.get()),
            "dm_bold_code": bool(self.dm_bold_code_var.get()),
            "dm_size_name": self.dm_size_name_var.get(),
            "dm_size_date": self.dm_size_date_var.get(),
            "dm_size_expiry": self.dm_size_expiry_var.get(),
            "dm_size_batch": self.dm_size_batch_var.get(),
            "dm_size_code": self.dm_size_code_var.get(),
            "dm_date_format": self.dm_date_format_var.get(),
            "dm_expiry_format": self.dm_expiry_format_var.get(),
            "profiles": self._profiles,
            "scanner_mode": self.scanner_mode_var.get(),
            "scanner_port": self.scanner_port_var.get(),
            "pending_update": self._pending_update_path or "",
            "pending_update_version": self._pending_update_version or "",
            "max_token": self._obfuscate_secret(self.max_token_var.get()),
            "max_user_id": self._obfuscate_secret(self.max_user_id_var.get()),
            "feedback_server_url": self.feedback_server_url_var.get(),
            "feedback_server_key": self._obfuscate_secret(self.feedback_server_key_var.get()),
            "pending_update_url": getattr(self, "_pending_update_url", "") or "",
            "recent_loaded": list(self.recent_loaded),
            "recent_generated": list(self.recent_generated),
        }
        try:
            with open(cfg, "w", encoding="utf-8") as fh:
                json.dump(data, fh, ensure_ascii=False, indent=2)
        except OSError:
            pass

    def _collect_settings_dump(self) -> dict:
        """Собирает в словарь все настройки приложения (для экспорта/импорта).
        Включает текущие значения из Tk-переменных плюс профили этикеток."""
        return {
            "last_output_dir": self.last_output_dir or "",
            "last_dir": self.last_dir or "",
            "dark_mode": bool(self.dark_var.get()),
            "auto_theme": bool(self.auto_theme_var.get()),
            "theme": self.theme_key,
            "escape_mode": self.escape_mode_var.get(),
            "merge_csv": bool(self.merge_csv_var.get()),
            "scanner_enabled": bool(self.scanner_enabled.get()),
            "scanner_mode": self.scanner_mode_var.get(),
            "scanner_port": self.scanner_port_var.get(),
            "dm_label_size": self.dm_label_size_var.get(),
            "dm_code_pos": self.dm_code_pos_var.get(),
            # Секреты (max_token/max_user_id/feedback_server_key) НЕ попадают
            # в экспортируемый файл — только адрес сервера отчётности.
            "feedback_server_url": self.feedback_server_url_var.get(),
            "dm_group": self.dm_group_var.get(),
            "dm_show_date": bool(self.dm_show_date_var.get()),
            "dm_show_expiry": bool(self.dm_show_expiry_var.get()),
            "dm_show_batch": bool(self.dm_show_batch_var.get()),
            "dm_show_code": bool(self.dm_show_code_var.get()),
            "dm_show_short": bool(self.dm_show_short_var.get()),
            "dm_bold_name": bool(self.dm_bold_name_var.get()),
            "dm_bold_date": bool(self.dm_bold_date_var.get()),
            "dm_bold_expiry": bool(self.dm_bold_expiry_var.get()),
            "dm_bold_batch": bool(self.dm_bold_batch_var.get()),
            "dm_bold_code": bool(self.dm_bold_code_var.get()),
            "dm_size_name": self.dm_size_name_var.get(),
            "dm_size_date": self.dm_size_date_var.get(),
            "dm_size_expiry": self.dm_size_expiry_var.get(),
            "dm_size_batch": self.dm_size_batch_var.get(),
            "dm_size_code": self.dm_size_code_var.get(),
            "dm_date_format": self.dm_date_format_var.get(),
            "dm_expiry_format": self.dm_expiry_format_var.get(),
            "profiles": self._profiles,
        }

    def _export_settings(self) -> None:
        """Сохраняет все настройки в выбранный .json (для переноса на другой ПК)."""
        default_dir = self.last_dir or self.last_output_dir or str(Path.home())
        selected = filedialog.asksaveasfilename(
            title="Экспорт настроек",
            initialdir=default_dir if os.path.isdir(default_dir) else str(Path.home()),
            initialfile="DCTools_settings.json",
            defaultextension=".json",
            filetypes=(("JSON files", "*.json"), ("All files", "*.*")),
            confirmoverwrite=False,
        )
        if not selected:
            return
        dump = {"version": APP_VERSION, "settings": self._collect_settings_dump()}
        try:
            with open(selected, "w", encoding="utf-8") as fh:
                json.dump(dump, fh, ensure_ascii=False, indent=2)
        except OSError as exc:
            messagebox.showerror("Ошибка", f"Не удалось сохранить настройки:\n{exc}")
            return
        if os.path.isdir(str(Path(selected).parent)):
            self.last_dir = str(Path(selected).parent)
        self._log_op(f"Настройки экспортированы: {selected}")
        messagebox.showinfo("Экспорт настроек", f"Настройки сохранены:\n{selected}")

    def _import_settings(self) -> None:
        """Загружает настройки из выбранного .json (перенос с другого ПК)."""
        default_dir = self.last_dir or self.last_output_dir or str(Path.home())
        selected = filedialog.askopenfilename(
            title="Импорт настроек",
            initialdir=default_dir if os.path.isdir(default_dir) else str(Path.home()),
            filetypes=(("JSON files", "*.json"), ("All files", "*.*")),
        )
        if not selected:
            return
        try:
            with open(selected, "r", encoding="utf-8") as fh:
                data = json.load(fh)
        except (OSError, ValueError) as exc:
            messagebox.showerror("Ошибка", f"Не удалось прочитать файл:\n{exc}")
            return
        if not isinstance(data, dict):
            messagebox.showerror("Ошибка", "Файл некорректен: нет данных настроек.")
            return
        # поддерживаем и отдельный файл настроек, и вложенный в {"settings": {...}}
        settings = data.get("settings") if isinstance(data.get("settings"), dict) else data
        self._apply_settings_dump(settings)
        self._save_config()
        self._refresh_profiles_combo()
        self._update_live_mock()
        self._log_op(f"Настройки импортированы: {selected}")
        messagebox.showinfo("Импорт настроек", "Настройки успешно применены.")

    def _apply_settings_dump(self, settings: dict) -> None:
        """Применяет словарь настроек к Tk-переменным (общий для импорта)."""
        if not isinstance(settings, dict):
            return
        try:
            if isinstance(settings.get("last_dir"), str) and settings["last_dir"]:
                self.last_dir = settings["last_dir"]
        except Exception:
            pass
        try:
            self.dark_var.set(bool(settings.get("dark_mode", False)))
            self.auto_theme_var.set(bool(settings.get("auto_theme", False)))
        except Exception:
            pass
        try:
            mode = settings.get("escape_mode")
            if mode in ("gs", "1c", "ozon"):
                self.escape_mode_var.set(mode)
        except Exception:
            pass
        try:
            self.merge_csv_var.set(bool(settings.get("merge_csv", False)))
        except Exception:
            pass
        try:
            self.scanner_mode_var.set(settings.get("scanner_mode", "keyboard"))
        except Exception:
            pass
        try:
            port = settings.get("scanner_port")
            if isinstance(port, str):
                self.scanner_port_var.set(port)
        except Exception:
            pass
        try:
            token = settings.get("max_token")
            if isinstance(token, str):
                self.max_token_var.set(self._deobfuscate_secret(token))
            user_id = settings.get("max_user_id")
            if isinstance(user_id, str):
                self.max_user_id_var.set(self._deobfuscate_secret(user_id))
            server_url = settings.get("feedback_server_url")
            if isinstance(server_url, str):
                self.feedback_server_url_var.set(server_url)
            server_key = settings.get("feedback_server_key")
            if isinstance(server_key, str):
                self.feedback_server_key_var.set(self._deobfuscate_secret(server_key))
        except Exception:
            pass
        try:
            if isinstance(settings.get("dm_label_size"), str):
                self.dm_label_size_var.set(settings["dm_label_size"])
        except Exception:
            pass
        try:
            code_pos = settings.get("dm_code_pos")
            if code_pos in ("По центру", "Слева", "Справа"):
                self.dm_code_pos_var.set(code_pos)
        except Exception:
            pass
        try:
            if isinstance(settings.get("dm_group"), str):
                self.dm_group_var.set(settings["dm_group"])
        except Exception:
            pass
        for key, var_name in (
            ("dm_show_date", "dm_show_date_var"),
            ("dm_show_expiry", "dm_show_expiry_var"),
            ("dm_show_batch", "dm_show_batch_var"),
            ("dm_show_code", "dm_show_code_var"),
            ("dm_show_short", "dm_show_short_var"),
            ("dm_bold_name", "dm_bold_name_var"),
            ("dm_bold_date", "dm_bold_date_var"),
            ("dm_bold_expiry", "dm_bold_expiry_var"),
            ("dm_bold_batch", "dm_bold_batch_var"),
            ("dm_bold_code", "dm_bold_code_var"),
        ):
            try:
                if key in settings:
                    getattr(self, var_name).set(bool(settings[key]))
            except Exception:
                pass
        for key, var_name in (
            ("dm_size_name", "dm_size_name_var"),
            ("dm_size_date", "dm_size_date_var"),
            ("dm_size_expiry", "dm_size_expiry_var"),
            ("dm_size_batch", "dm_size_batch_var"),
            ("dm_size_code", "dm_size_code_var"),
            ("dm_date_format", "dm_date_format_var"),
            ("dm_expiry_format", "dm_expiry_format_var"),
        ):
            try:
                val = settings.get(key)
                if isinstance(val, str):
                    if var_name.endswith("_format_var"):
                        if val in self.DATE_FORMATS:
                            getattr(self, var_name).set(val)
                    else:
                        getattr(self, var_name).set(val)
            except Exception:
                pass
        saved_profiles = settings.get("profiles")
        if isinstance(saved_profiles, dict):
            self._profiles = {
                str(name): dict(profile)
                for name, profile in saved_profiles.items()
                if isinstance(profile, dict)
            }

    def _clear_input_fields(self) -> None:
        """Очищает текстовые поля на всех вкладках, где есть ввод.

        Файлы, размеры и тумблеры не трогаем — сбрасываем только введённый
        текст, чтобы случайно не потерять выбранные источники."""
        cleared = 0
        for var in (
            self.dm_date_var, self.dm_expiry_var, self.dm_batch_var, self.dm_name_var,
            self.et_gtin_var, self.et_name_var, self.et_date_var, self.et_expiry_var,
            self.et_batch_var, self.et_heading_var,
            self.quick_code_var, self.conv_file_var, self.conv_folder_var,
        ):
            try:
                if var.get():
                    var.set("")
                    cleared += 1
            except Exception:
                pass
        try:
            self.quick_status_var.set("Вставьте код маркировки и нажмите «Проверить»")
        except Exception:
            pass
        self._update_live_mock()
        self._global_log(f"Очищено полей ввода: {cleared}")
        self.dm_status_var.set("Поля очищены — выберите файл с кодами")

    def _show_dm_help(self) -> None:
        """Пояснения к кнопкам вкладки «Этикетки DataMatrix»."""
        help_text = (
            "«Сгенерировать PDF»\n"
            "Берёт коды из выбранных CSV или PDF (DataMatrix читается со страниц "
            "заказа), для каждого кода строит GS1 DataMatrix через zint и кладёт его "
            "на этикетку выбранного размера вместе с датой производства, сроком "
            "годности, партией и наименованием. После сборки каждый код "
            "декодируется обратно: если DataMatrix не совпал с исходным, вы "
            "получите предупреждение, а не молча испорченную этикетку.\n\n"
            "«Предпросмотр»\n"
            "Показывает первые 30 этикеток, собранных тем же генератором, что и "
            "печать (в основе — настоящий PDF). Поэтому переносы строк, размер "
            "шрифта и положение кода видны ровно так, как напечатается.\n\n"
            "«Печать»\n"
            "Строит те же этикетки во временный PDF и открывает системный диалог "
            "выбора принтера. После закрытия диалога временный файл удаляется.\n\n"
            "«Экспорт PNG»\n"
            "Сохраняет каждую этикетку отдельным PNG-файлом 300 dpi в выбранную "
            "папку — удобно для вставки в макеты и передачи в типографию.\n\n"
            "«Проверить коды»\n"
            "Проверяет только структуру кодов: GTIN и контрольную цифру, наличие "
            "серии (AI 21), криптохвост 91/92 и дубликаты. Ничего не печатает и не "
            "изменяет файлы.\n\n"
            "«Отчёт о партии»\n"
            "Выгружает Excel-сводку: сколько всего кодов, сколько уникальных GTIN и "
            "серий, есть ли дубликаты.\n\n"
            "«Этикетка без DataMatrix»\n"
            "Печатает одну этикетку только из текстовых полей (дата, срок, партия, "
            "наименование) — без кода маркировки.\n\n"
            "«Открыть PDF» / «Открыть папку»\n"
            "Открывают последний созданный PDF или папку с результатом.\n\n"
            "«Очистить поля»\n"
            "Сбрасывает введённые дату, срок, партию и наименование, оставляя "
            "выбранный файл и размер этикетки."
        )

        win = tk.Toplevel(self.root)
        self._add_dialog_logo(win)
        win.title("Что делают кнопки")
        win.geometry("620x520")
        win.transient(self.root)
        body = ttk.Frame(win)
        body.pack(fill="both", expand=True, padx=8, pady=8)
        text = tk.Text(body, wrap="word", font=("Segoe UI", 9), padx=8, pady=6)
        scrollbar = ttk.Scrollbar(body, orient="vertical", command=text.yview)
        text.configure(yscrollcommand=scrollbar.set)
        scrollbar.pack(side="right", fill="y")
        text.pack(side="left", fill="both", expand=True)
        text.insert("1.0", help_text)
        text.configure(state="disabled")
        RoundedButton(
            win, text="Закрыть", command=win.destroy,
            style="Neutral", padding=(12, 6),
            icon=ACTION_ICONS["close"]).pack(pady=(0, 10))
        win.update_idletasks()
        _center_window_over(win, self.root)

    def _feedback_server_settings(self, parent: tk.Misc) -> None:
        """Настройка адреса и ключа сервера отчётности (токен MAX — на сервере)."""
        win = tk.Toplevel(self.root)
        self._add_dialog_logo(win)
        win.title("Сервер отчётности")
        win.geometry("620x230")
        win.transient(parent)
        frame = ttk.Frame(win, padding=12)
        frame.pack(fill="both", expand=True)
        frame.columnconfigure(1, weight=1)

        ttk.Label(frame, text="Адрес сервера:").grid(
            row=0, column=0, sticky="e", padx=(0, 8), pady=4)
        ttk.Entry(frame, textvariable=self.feedback_server_url_var).grid(
            row=0, column=1, sticky="ew", pady=4)

        ttk.Label(frame, text="Ключ (если задан):").grid(
            row=1, column=0, sticky="e", padx=(0, 8), pady=4)
        ttk.Entry(frame, textvariable=self.feedback_server_key_var, show="*").grid(
            row=1, column=1, sticky="ew", pady=4)

        ttk.Label(
            frame,
            text=("Например: https://feedback.example.ru/feedback\n"
                  "Если адрес пуст, отчёт уходит напрямую в MAX по токену, "
                  "а без токена — через GitHub."),
            foreground="#666666", justify="left", wraplength=560,
        ).grid(row=2, column=0, columnspan=2, sticky="w", pady=(8, 0))

        row = ttk.Frame(frame)
        row.grid(row=3, column=0, columnspan=2, sticky="e", pady=(12, 0))
        self._rbtn(
            row, text="Сохранить",
            command=lambda: (self._save_config(), win.destroy()),
            style="Accent", padding=(12, 6),
        ).pack(side="right")
        self._rbtn(
            row, text="Отмена", command=win.destroy,
            style="Neutral", padding=(12, 6),
        ).pack(side="right", padx=(0, 8))
        win.update_idletasks()
        _center_window_over(win, parent)

    def _open_feedback_dialog(self, topic: str = "Ошибка") -> None:
        """Форма «Сообщить об ошибке»: текст и вложения уходят в MAX ботом."""
        import feedback
        from version import APP_VERSION

        win = tk.Toplevel(self.root)
        self._add_dialog_logo(win)
        win.title("Сообщить об ошибке")
        win.geometry("820x640")
        win.transient(self.root)
        frame = ttk.Frame(win, padding=12)
        frame.pack(fill="both", expand=True)
        frame.columnconfigure(1, weight=1)

        ttk.Label(frame, text="Тема:").grid(row=0, column=0, sticky="e", padx=(0, 8))
        topic_var = tk.StringVar(value=topic)
        ttk.Combobox(
            frame, textvariable=topic_var,
            values=("Ошибка", "Предложение", "Вопрос"),
            state="readonly", width=16,
        ).grid(row=0, column=1, sticky="w")
        max_note = ttk.Label(
            frame, text="сообщение уйдёт в MAX →",
            foreground="#4C6FFF", cursor="hand2",
        )
        max_note.grid(row=0, column=2, sticky="e", padx=(8, 0))
        max_note.bind("<Button-1>", lambda _e: self._open_max())

        ttk.Label(frame, text="Описание:").grid(
            row=1, column=0, sticky="ne", padx=(0, 8), pady=(8, 0)
        )
        desc = tk.Text(frame, height=9, wrap="word")
        desc.grid(row=1, column=1, sticky="ew", pady=(8, 0))

        ttk.Label(frame, text="Связаться со мной\n(необязательно):").grid(
            row=2, column=0, sticky="ne", padx=(0, 8), pady=(8, 0)
        )
        contact_row = ttk.Frame(frame)
        contact_row.grid(row=2, column=1, columnspan=2, sticky="ew", pady=(8, 0))
        ttk.Label(contact_row, text="Имя:").grid(row=0, column=0, padx=(0, 6))
        contact_name_var = tk.StringVar()
        ttk.Entry(contact_row, textvariable=contact_name_var, width=18).grid(
            row=0, column=1, sticky="ew")
        ttk.Label(contact_row, text="Телефон или почта:").grid(
            row=0, column=2, padx=(10, 6))
        contact_info_var = tk.StringVar()
        ttk.Entry(contact_row, textvariable=contact_info_var).grid(
            row=0, column=3, sticky="ew")
        contact_row.columnconfigure(1, weight=1)
        contact_row.columnconfigure(3, weight=1)

        def contact_text() -> str:
            name = contact_name_var.get().strip()
            info = contact_info_var.get().strip()
            if name and info:
                return f"{name} — {info}"
            return name or info

        ttk.Label(frame, text="Вложения:").grid(
            row=3, column=0, sticky="ne", padx=(0, 8), pady=(8, 0)
        )
        files_frame = ttk.Frame(frame)
        files_frame.grid(row=3, column=1, columnspan=2, sticky="ew", pady=(8, 0))
        files_frame.columnconfigure(0, weight=1)
        files_list = tk.Listbox(
            files_frame, height=3, relief="flat", borderwidth=0,
            highlightthickness=0, activestyle="none")
        files_list.grid(row=0, column=0, sticky="ew")
        attachments: list[Path] = []

        def refresh_files() -> None:
            files_list.delete(0, "end")
            if not attachments:
                files_list.insert(
                    "end", "  файлов нет — нажмите «Прикрепить файл» или Ctrl+V")
                return
            for path in attachments:
                kind = "картинка" if feedback.attachment_kind(path) == "image" else "файл"
                size_mb = path.stat().st_size / (1024 * 1024)
                files_list.insert("end", f"{path.name}  ({kind}, {size_mb:.1f} МБ)")

        def add_files() -> None:
            selected = filedialog.askopenfilenames(
                parent=win,
                title="Прикрепить файлы",
                filetypes=(
                    ("Изображения и документы",
                     "*.png *.jpg *.jpeg *.pdf *.txt *.docx *.xlsx *.log *.zip"),
                    ("Все файлы", "*.*"),
                ),
            )
            for item in selected:
                path = Path(item)
                if path not in attachments:
                    attachments.append(path)
            refresh_files()

        def remove_file() -> None:
            selection = files_list.curselection()
            if selection:
                attachments.pop(selection[0])
                refresh_files()

        def paste_clipboard() -> None:
            """Добавляет вложение из буфера обмена: скриншот или копии файлов."""
            paths = clipboard_attachments()
            if not paths:
                messagebox.showinfo(
                    "Вставить из буфера",
                    "В буфере обмена нет картинки или файлов.\n"
                    "Скопируйте скриншот (Win+Shift+S, затем Ctrl+C) и снова Ctrl+V.",
                    parent=win,
                )
                return
            added = 0
            for path in paths:
                if path not in attachments:
                    attachments.append(path)
                    added += 1
            refresh_files()
            if added:
                self._feedback_status_var.set(
                    f"Добавлено из буфера: {added}. Проверьте список вложений.")

        def on_ctrl_v(_event=None):
            """Ctrl+V: картинка/файлы из буфера идут во вложения, текст — в поле."""
            if not clipboard_attachments():
                return None
            paste_clipboard()
            return "break"

        desc.bind("<Control-v>", on_ctrl_v)
        win.bind("<Control-v>", on_ctrl_v)

        files_buttons = ttk.Frame(files_frame)
        files_buttons.grid(row=1, column=0, sticky="w", pady=(6, 0))
        self._rbtn(files_buttons, text="Прикрепить файл", command=add_files,
                   style="Neutral", padding=(10, 5)).pack(side="left")
        self._rbtn(files_buttons, text="Вставить скриншот", command=paste_clipboard,
                   style="Neutral", padding=(10, 5)).pack(side="left", padx=(6, 0))
        self._rbtn(files_buttons, text="Убрать", command=remove_file,
                   style="Neutral", padding=(10, 5)).pack(side="left", padx=(6, 0))
        refresh_files()

        ttk.Label(
            frame,
            text="Отчёт уйдёт в MAX боту DC Tools — настраивать ничего не нужно.\n"
                 "Скриншот из буфера добавляется по Ctrl+V. Лимиты MAX: "
                 "изображения до 50 МБ, документы до 4 ГБ, до 12 вложений.",
            foreground="#666666", wraplength=560, justify="left",
        ).grid(row=4, column=0, columnspan=2, sticky="w", pady=(6, 0))


        self._feedback_status_var = tk.StringVar(
            value="Проверьте отчёт и нажмите «Отправить»")
        ttk.Label(
            frame, textvariable=self._feedback_status_var,
            foreground="#666666", wraplength=560, justify="left",
        ).grid(row=7, column=0, columnspan=2, sticky="w", pady=(8, 0))

        def send() -> None:
            text_body = desc.get("1.0", "end").strip()
            if not text_body:
                messagebox.showerror("Сообщить об ошибке", "Опишите проблему.", parent=win)
                return
            problems = feedback.validate_attachments(attachments)
            if problems:
                messagebox.showerror("Сообщить об ошибке", "\n".join(problems), parent=win)
                return
            self._save_config()
            report = feedback.build_report(
                topic_var.get(), text_body, contact_text(), APP_VERSION
            )
            paths = list(attachments)
            token = feedback.effective_token(self.max_token_var.get())
            user_id = feedback.effective_user_id(self.max_user_id_var.get())
            server_url = self.feedback_server_url_var.get().strip()
            if server_url:
                # Безопасность: адрес сервера отчётности обязан быть HTTPS,
                # иначе ключ (X-Feedback-Key) и отчёт уйдут открытым текстом
                # и их сможет перехватить любой в локальной сети.
                if not server_url.lower().startswith("https://"):
                    messagebox.showwarning(
                        "Сервер отчётности",
                        "Адрес сервера отчётности должен начинаться с https://.\n"
                        "Исправьте адрес в настройках и повторите отправку.",
                    )
                    return
                # Приоритет — сервер отчётности: токен MAX остаётся на сервере.
                server_key = self.feedback_server_key_var.get().strip()
                send_button.configure(state="disabled")
                self._feedback_status_var.set("Отправка через сервер…")

                def work_server() -> None:
                    try:
                        sent = feedback.send_via_server(
                            server_url, server_key, report, paths)
                        self.events.put(
                            ("feedback_done",
                             f"Отчёт отправлен через сервер ({sent} влож.)."))
                    except Exception as exc:
                        self.events.put(("feedback_error", str(exc)))

                threading.Thread(target=work_server, daemon=True).start()
                return
            if not token:
                # Без токена MAX отправка невозможна — предлагаем GitHub,
                # чтобы отчёт с описанием всё равно не потерялся.
                body = report
                if paths:
                    body += "\n\nВложения: " + ", ".join(p.name for p in paths)
                if messagebox.askyesno(
                        "Сообщить об ошибке",
                        "Токен бота MAX не задан, отправить в MAX не получится.\n"
                        "Открыть создание issue на GitHub с этим отчётом?",
                        parent=win):
                    import urllib.parse
                    import webbrowser as _wb
                    title = f"[{topic_var.get()}] {text_body.splitlines()[0][:80]}"
                    _wb.open("https://github.com/dreamlowa/DCTools/issues/new?"
                             + urllib.parse.urlencode({"title": title, "body": body}))
                return
            send_button.configure(state="disabled")
            self._feedback_status_var.set("Отправка…")

            def work() -> None:
                try:
                    sent = feedback.send_feedback(
                        token, user_id, report, paths,
                        progress=lambda message: self.events.put(
                            ("feedback_status", message)
                        ),
                    )
                    self.events.put(
                        ("feedback_done", f"Сообщение отправлено в MAX ({sent} сообщ.).")
                    )
                except Exception as exc:
                    self.events.put(("feedback_error", str(exc)))

            threading.Thread(target=work, daemon=True).start()


        btn_row = ttk.Frame(frame)
        btn_row.grid(row=8, column=0, columnspan=2, sticky="ew", pady=(10, 0))
        alt_row = ttk.Frame(frame)
        alt_row.grid(row=9, column=0, columnspan=2, sticky="w", pady=(8, 0))

        def build_text() -> str | None:
            body = desc.get("1.0", "end").strip()
            if not body:
                messagebox.showerror("Сообщить об ошибке", "Опишите проблему.", parent=win)
                return None
            return feedback.build_report(
                topic_var.get(), body, contact_text(), APP_VERSION)

        def save_zip() -> None:
            text_body = build_text()
            if text_body is None:
                return
            target = filedialog.asksaveasfilename(
                parent=win, title="Сохранить отчёт", defaultextension=".zip",
                initialfile="dctools_report.zip",
                filetypes=(("ZIP архив", "*.zip"),))
            if not target:
                return
            try:
                feedback.make_report_zip(Path(target), text_body, list(attachments))
            except Exception as exc:
                messagebox.showerror("Сохранить отчёт", str(exc), parent=win)
                return
            messagebox.showinfo(
                "Сохранить отчёт",
                f"Отчёт сохранён:\n{target}\n\nЕго можно отправить любым способом — "
                "почтой, в мессенджере или приложить к задаче.",
                parent=win)

        def make_email() -> None:
            text_body = build_text()
            if text_body is None:
                return
            import tempfile
            try:
                payload = feedback.build_eml(
                    text_body, f"[DC Tools] {topic_var.get()}", "", list(attachments))
                path = Path(tempfile.gettempdir()) / "dctools_report.eml"
                path.write_bytes(payload)
                os.startfile(str(path))
            except Exception as exc:
                messagebox.showerror("Письмо", f"Не удалось открыть письмо: {exc}",
                                     parent=win)
                return
            self._feedback_status_var.set(
                "Открыто письмо с отчётом — впишите адрес получателя и отправьте.")
        send_button = self._rbtn(btn_row, text="Отправить", command=send,
                                 style="Accent", padding=(14, 6))
        send_button.pack(side="right")
        self._feedback_send_button = send_button
        self._rbtn(btn_row, text="Закрыть", command=win.destroy,
                   style="Neutral", padding=(12, 6)).pack(
            side="right", padx=(0, 8)
        )
        self._rbtn(
            alt_row, text="В файл…", command=save_zip,
            style="Neutral", padding=(12, 6),
        ).pack(side="left")
        self._rbtn(
            alt_row, text="Письмом…", command=make_email,
            style="Neutral", padding=(12, 6),
        ).pack(side="left", padx=(8, 0))
        self._rbtn(
            alt_row, text="GitHub",
            command=lambda: self._open_github_issue(
                "bug" if topic_var.get() == "Ошибка" else "feature"),
            style="Neutral", padding=(12, 6),
        ).pack(side="left", padx=(8, 0))
        self._rbtn(
            alt_row, text="Сервер…",
            command=lambda: self._feedback_server_settings(win),
            style="Neutral", padding=(12, 6),
        ).pack(side="left", padx=(8, 0))
        self._theme_dialog(win)
        win.update_idletasks()
        _center_window_over(win, self.root)

    def _export_batch_report(self) -> None:
        """Сохраняет текстовый отчёт о партии этикеток (.txt) в главном потоке."""
        import datetime
        if getattr(self, "_last_generated_pdf", None):
            default_pdf = Path(self._last_generated_pdf)
        else:
            default_pdf = Path(self.dm_pdf_var.get().strip()) if self.dm_pdf_var.get().strip() else None
        default_dir = self.last_dir or self.last_output_dir or str(Path.home())
        selected = filedialog.asksaveasfilename(
            title="Сохранить Отчёт",
            initialdir=default_dir if os.path.isdir(default_dir) else str(Path.home()),
            initialfile="Отчёт_о_партии.txt",
            defaultextension=".txt",
            filetypes=(("Text files", "*.txt"), ("All files", "*.*")),
            confirmoverwrite=False,
        )
        if not selected:
            return
        total_codes = 0
        try:
            from converter import parse_csv_codes
            csv_text = self._collect_dm_csv_text()
            total_codes = len(parse_csv_codes(csv_text))
        except Exception:
            total_codes = 0
        pages = getattr(self, "_last_generated_pages", 0)
        lines = [
            "===== Отчёт о партии этикеток =====",
            f"Дата/время: {datetime.datetime.now().strftime('%Y-%m-%d %H:%M:%S')}",
            f"Всего кодов: {total_codes}",
            f"Наименование: {self.dm_name_var.get().strip()}",
            f"Дата производства: {self.dm_date_var.get().strip()}",
            f"Годен до: {self.dm_expiry_var.get().strip()}",
            f"Партия: {self.dm_batch_var.get().strip()}",
            f"Размер этикетки: {self.dm_label_size_var.get().strip()}",
            f"Путь к PDF: {str(default_pdf) if default_pdf else '—'}",
            f"Количество страниц: {pages}",
            "===================================",
        ]
        try:
            with open(selected, "w", encoding="utf-8") as fh:
                fh.write("\n".join(lines) + "\n")
        except OSError as exc:
            messagebox.showerror("Ошибка", f"Не удалось сохранить отчёт:\n{exc}")
            return
        if os.path.isdir(str(Path(selected).parent)):
            self.last_dir = str(Path(selected).parent)
        self._log_op(f"Отчёт о партии сохранён: {selected}")
        messagebox.showinfo("Отчёт", f"Отчёт сохранён:\n{selected}")

    # ------------------------------------------------------------------
    # Вкладка «Сканер»: аккумуляция считанных кодов
    # ------------------------------------------------------------------
    def _scanner_track_code(self, val: str) -> None:
        """Добавляет считанный код в список вкладки «Сканер», если она есть."""
        try:
            if not hasattr(self, "scanner_log"):
                return
            log = self.scanner_log
            log.configure(state="normal")
            log.insert("end", val + "\n")
            log.see("end")
            log.configure(state="disabled")
            n = len(str(log.get("1.0", "end-1c")).splitlines())
            self.scanner_counter_label.configure(text=f"Считано кодов: {n}")
        except Exception:
            pass

    def _scanner_clear(self) -> None:
        """Очищает список считанных кодов во вкладке «Сканер»."""
        try:
            self.scanner_log.configure(state="normal")
            self.scanner_log.delete("1.0", "end")
            self.scanner_log.configure(state="disabled")
            self.scanner_counter_label.configure(text="Считано кодов: 0")
        except Exception:
            pass

    def _scanner_export_xlsx(self) -> None:
        """Сохраняет накопленные коды в Excel-файл (по одному коду на строку)."""
        try:
            text = self.scanner_log.get("1.0", "end-1c")
        except Exception:
            text = ""
        codes = [ln for ln in text.splitlines() if ln.strip()]
        if not codes:
            messagebox.showinfo("Сканер", "Список пуст — сначала считайте коды.")
            return
        out = filedialog.asksaveasfilename(
            title="Сохранить коды в Excel",
            initialdir=self._dialog_initial_dir(),
            initialfile="отсканированные_коды.xlsx",
            defaultextension=".xlsx",
            filetypes=(("Excel files", "*.xlsx"), ("All files", "*.*")),
        )
        if not out:
            return
        import openpyxl
        try:
            wb = openpyxl.Workbook()
            ws = wb.active
            ws.title = "Коды"
            ws.append(["№", "Код маркировки"])
            for i, c in enumerate(codes, 1):
                ws.append([i, c])
            wb.save(out)
        except OSError as exc:
            messagebox.showerror("Ошибка", f"Не удалось сохранить Excel:\n{exc}")
            return
        self._log_op(f"Сканер: экспортировано {len(codes)} кодов в {out}")
        messagebox.showinfo("Сканер", f"Сохранено кодов: {len(codes)}\n{out}")

    def _scanner_save_csv(self) -> None:
        """Сохраняет накопленные коды в CSV-файл (по одному коду на строку)."""
        try:
            text = self.scanner_log.get("1.0", "end-1c")
        except Exception:
            text = ""
        codes = [ln for ln in text.splitlines() if ln.strip()]
        if not codes:
            messagebox.showinfo("Сканер", "Список пуст — сначала считайте коды.")
            return
        out = filedialog.asksaveasfilename(
            title="Сохранить коды в CSV",
            initialdir=self._dialog_initial_dir(),
            initialfile="отсканированные_коды.csv",
            defaultextension=".csv",
            filetypes=(("CSV files", "*.csv"), ("All files", "*.*")),
        )
        if not out:
            return
        try:
            with open(out, "w", encoding="utf-8-sig", newline="") as fh:
                fh.write("\r\n".join(codes) + "\r\n")
        except OSError as exc:
            messagebox.showerror("Ошибка", f"Не удалось сохранить CSV:\n{exc}")
            return
        self._log_op(f"Сканер: сохранено {len(codes)} кодов в {out}")
        messagebox.showinfo("Сканер", f"Сохранено кодов: {len(codes)}\n{out}")

    # ------------------------------------------------------------------
    # Слияние CSV с дедупликацией
    # ------------------------------------------------------------------
    def _merge_csv_dialog(self) -> None:
        """Объединяет несколько CSV в один, удаляя дубликаты кода."""
        files = filedialog.askopenfilenames(
            title="Выберите CSV-файлы для слияния",
            initialdir=self._dialog_initial_dir(),
            filetypes=(("CSV files", "*.csv"), ("Text files", "*.txt"), ("All files", "*.*")),
        )
        if not files:
            return
        self._remember_dir(str(Path(files[0]).parent))
        out = filedialog.asksaveasfilename(
            title="Сохранить объединённый CSV",
            initialdir=str(Path(files[0]).parent),
            initialfile="объединённые_коды.csv",
            defaultextension=".csv",
            filetypes=(("CSV files", "*.csv"), ("All files", "*.*")),
        )
        if not out:
            return

        total = added = dup = 0
        seen: set[str] = set()
        lines_out: list[str] = []
        try:
            for f in files:
                with open(f, "r", encoding="utf-8-sig") as fh:
                    for raw in fh:
                        cell = raw.rstrip("\r\n").strip()
                        if not cell:
                            continue
                        total += 1
                        if cell in seen:
                            dup += 1
                            continue
                        seen.add(cell)
                        lines_out.append(cell)
            added = len(lines_out)
            with open(out, "w", encoding="utf-8-sig", newline="") as fh:
                fh.write("\r\n".join(lines_out))
                if lines_out:
                    fh.write("\r\n")
        except (OSError, ValueError) as exc:
            messagebox.showerror("Ошибка", f"Не удалось выполнить слияние:\n{exc}")
            return
        self._log_op(
            f"Слияние CSV: {len(files)} файлов, всего строк {total}, "
            f"уникальных {added}, дублей удалено {dup}"
        )
        messagebox.showinfo(
            "Слияние завершено",
            f"Файлов: {len(files)}\nВсего строк: {total}\n"
            f"Уникальных (записано): {added}\nДублей удалено: {dup}\n\n"
            f"Сохранено: {out}",
        )

    # ------------------------------------------------------------------
    # Excel-дашборд по партии
    # ------------------------------------------------------------------
    def _dashboard_dialog(self) -> None:
        """Строит Excel-дашборд по CSV-партии: статистика GTIN, серии, коды."""
        files = filedialog.askopenfilenames(
            title="Выберите CSV-файл(ы) с кодами",
            initialdir=self._dialog_initial_dir(),
            filetypes=(("CSV files", "*.csv"), ("Text files", "*.txt"), ("All files", "*.*")),
        )
        if not files:
            return
        self._remember_dir(str(Path(files[0]).parent))
        out = filedialog.asksaveasfilename(
            title="Сохранить дашборд",
            initialdir=str(Path(files[0]).parent),
            initialfile="дашборд_партии.xlsx",
            defaultextension=".xlsx",
            filetypes=(("Excel files", "*.xlsx"), ("All files", "*.*")),
        )
        if not out:
            return

        import openpyxl
        from openpyxl.styles import Font, PatternFill

        # собираем уникальные коды
        seen: set[str] = set()
        for f in files:
            try:
                with open(f, "r", encoding="utf-8-sig") as fh:
                    for raw in fh:
                        c = raw.rstrip("\r\n").strip()
                        if c:
                            seen.add(c)
            except OSError as exc:
                messagebox.showerror("Ошибка", f"Не удалось прочитать {f}:\n{exc}")
                return
        codes = list(seen)

        # парсим GTIN
        gtin_counter: dict[str, int] = {}
        gtin_counts_total = 0
        for c in codes:
            if c.startswith("01") and len(c) >= 16:
                g = c[2:16]
                gtin_counter[g] = gtin_counter.get(g, 0) + 1
                gtin_counts_total += 1
            elif c.startswith("01"):
                g = c[2:]
                gtin_counter[g] = gtin_counter.get(g, 0) + 1
                gtin_counts_total += 1
        gtin_ranked = sorted(gtin_counter.items(), key=lambda kv: -kv[1])

        header_fill = PatternFill("solid", fgColor="DDEBF7")
        bold = Font(bold=True)

        wb = openpyxl.Workbook()
        ws = wb.active
        ws.title = "Статистика"
        ws["A1"] = "Дашборд партии"
        ws["A1"].font = Font(bold=True, size=14)
        rows = [
            ["Всего уникальных кодов", len(codes)],
            ["Всего строк в файлах", gtin_counts_total],
            ["Количество GTIN", len(gtin_counter)],
        ]
        r = 3
        for k, v in rows:
            ws.cell(row=r, column=1, value=k).font = bold
            ws.cell(row=r, column=2, value=v)
            r += 1

        # лист GTIN
        ws2 = wb.create_sheet("По GTIN")
        ws2.append(["GTIN (01)", "Кол-во", "Доля"])
        tot = sum(v for _, v in gtin_ranked) or 1
        for g, n in gtin_ranked:
            ws2.append([g, n, round(n / tot * 100, 2)])
        for c in ws2[1]:
            c.font = bold
            c.fill = header_fill

        # лист со всеми кодами
        ws3 = wb.create_sheet("Коды")
        ws3.append(["№", "Код маркировки"])
        for i, c in enumerate(codes, 1):
            ws3.append([i, c])
        for c in ws3[1]:
            c.font = bold
            c.fill = header_fill

        try:
            wb.save(out)
        except OSError as exc:
            messagebox.showerror("Ошибка", f"Не удалось сохранить дашборд:\n{exc}")
            return
        self._log_op(f"Excel-дашборд: уникальных кодов {len(codes)} из {len(files)} файлов -> {out}")
        messagebox.showinfo("Дашборд", f"Дашборд сохранён:\n{out}")

    # ------------------------------------------------------------------
    # Отчёт о печати за день: считfывает журнал и считает напечатанные
    # этикетки. Экспорт в Excel и в текстовый файл.
    # ------------------------------------------------------------------
    def _print_report_dialog(self) -> None:
        """Диалог отчёта о печати за выбранный день.

        Читает DCTools_log.txt, находит строки «Отправлено на печать: N
        этикеток» / «[Авто] Напечатано: N этикеток», группирует по файлам и
        типу печати, показывает сводку и позволяет сохранить в XLSX/CSV."""
        import datetime
        import re

        # выбор дня: сегодня или вчера (быстрый доступ)
        day = datetime.date.today()
        pick = messagebox.askyesno(
            "Отчёт о печати",
            "Показать отчёт о печати за СЕГОДНЯ?\n\n"
            "Да — за сегодня\nНет — выбрать дату вручную",
        )
        if not pick:
            from tkinter import simpledialog
            day_str = simpledialog.askstring(
                "Отчёт о печати",
                "Введите дату (ГГГГ-ММ-ДД):",
                parent=self.root,
                initialvalue=day.isoformat(),
            )
            if not day_str:
                return
            try:
                day = datetime.date.fromisoformat(day_str.strip())
            except ValueError:
                messagebox.showerror("Ошибка", "Неверная дата. Используйте формат ГГГГ-ММ-ДД.")
                return

        log_path = log_file_path()
        if not log_path.is_file():
            messagebox.showinfo("Отчёт", "Файл журнала ещё не создан.")
            return
        prefix = day.strftime("%Y-%m-%d")
        labels: list[tuple[str, str]] = []  # (время, строка)
        try:
            with open(log_path, "r", encoding="utf-8") as fh:
                for raw in fh:
                    m = re.match(r"\[(\d{4}-\d{2}-\d{2} \d{2}:\d{2}:\d{2})\] (.*)", raw)
                    if not m:
                        continue
                    stamp, text = m.group(1), m.group(2)
                    if not stamp.startswith(prefix):
                        continue
                    labels.append((stamp, text.strip()))
        except OSError as exc:
            messagebox.showerror("Ошибка", f"Не удалось прочитать журнал:\n{exc}")
            return

        # считаем печати
        total_dm = 0
        total_auto = 0
        total_ean = 0
        ean_matches = 0
        auto_files: list[str] = []
        for _stamp, text in labels:
            m = re.search(r"Отправлено на печать: (\d+) этикеток", text)
            if m:
                total_dm += int(m.group(1))
            m = re.search(r"\[Авто\] Напечатано: (\d+) этикеток из (.+)", text)
            if m:
                total_auto += int(m.group(1))
                auto_files.append(m.group(2))
            if "Печать этикетки EAN-13" in text:
                total_ean += 1
                ean_matches += 1

        grand = total_dm + total_auto + total_ean
        summary = (
            f"Отчёт о печати за {prefix}\n\n"
            f"Этикетки DataMatrix (ручная печать): {total_dm} шт.\n"
            f"Этикетки DataMatrix (авто из папки): {total_auto} шт.\n"
            f"Этикетки EAN-13 («Этикетка»): {total_ean} шт.\n"
            f"ИТОГО напечатано этикеток: {grand} шт.\n"
        )
        if auto_files:
            summary += "\nАвто-печать (файлы):\n" + "\n".join(f"  • {f}" for f in auto_files[:10])
        summary += f"\nСтрок в журнале: {len(labels)}"

        # экспорт
        want_export = messagebox.askyesno("Отчёт о печати", summary + "\n\nСохранить отчёт в файл?")
        if not want_export:
            messagebox.showinfo("Отчёт", summary)
            return
        out = filedialog.asksaveasfilename(
            title="Сохранить отчёт о печати",
            initialdir=self.last_dir or str(Path.home()),
            initialfile=f"отчёт_печать_{prefix}.xlsx",
            defaultextension=".xlsx",
            filetypes=(("Excel files", "*.xlsx"), ("CSV files", "*.csv"), ("All files", "*.*")),
        )
        if not out:
            return
        try:
            self._save_print_report(out, day, labels, total_dm, total_auto, total_ean)
        except Exception as exc:
            messagebox.showerror("Ошибка", f"Не удалось сохранить отчёт:\n{exc}")
            return
        self._log_op(f"Отчёт о печати за {prefix} сохранён: {out}")
        messagebox.showinfo("Отчёт", f"Отчёт сохранён:\n{out}")

    def _save_print_report(self, out: str, day, labels, total_dm: int,
                           total_auto: int, total_ean: int) -> None:
        """Пишет отчёт о печати в XLSX или CSV."""
        import datetime
        ext = Path(out).suffix.lower()
        rows = []
        for stamp, text in labels:
            rows.append([stamp, text])
        if ext == ".csv":
            with open(out, "w", encoding="utf-8-sig", newline="") as fh:
                import csv
                w = csv.writer(fh)
                w.writerow(["Время", "Событие"])
                w.writerow([day.isoformat(), f"ИТОГО этикеток: {total_dm + total_auto + total_ean}"])
                for r in rows:
                    w.writerow(r)
            return
        import openpyxl
        from openpyxl.styles import Font, PatternFill
        wb = openpyxl.Workbook()
        ws = wb.active
        ws.title = "Отчёт"
        ws["A1"] = f"Отчёт о печати за {day.isoformat()}"
        ws["A1"].font = Font(bold=True, size=14)
        ws["A3"] = "Этикетки DataMatrix (ручная печать)"
        ws["B3"] = total_dm
        ws["A4"] = "Этикетки DataMatrix (авто из папки)"
        ws["B4"] = total_auto
        ws["A5"] = "Этикетки EAN-13"
        ws["B5"] = total_ean
        ws["A6"] = "ИТОГО этикеток"
        ws["B6"] = total_dm + total_auto + total_ean
        ws["A6"].font = Font(bold=True)
        header_fill = PatternFill("solid", fgColor="DDEBF7")
        ws2 = wb.create_sheet("Журнал")
        ws2.append(["Время", "Событие"])
        for c in ws2[1]:
            c.font = Font(bold=True)
            c.fill = header_fill
        for r in rows:
            ws2.append(r)
        wb.save(out)

    # ------------------------------------------------------------------
    # Автомониторинг папки: новые PDF -> CSV без ручных действий
    # ------------------------------------------------------------------
    def _watch_folder_dialog(self) -> None:
        """Выбор папки для фонового мониторинга и запуск наблюдения.

        После выбора предлагает включить автопечать: новый PDF конвертируется
        в CSV, а затем этикетки отправляются на печать с текущими настройками
        вкладки «Этикетки DataMatrix» (размер, группа, поля)."""
        folder = filedialog.askdirectory(
            title="Папка для автомониторинга (новые PDF → CSV)",
            initialdir=self._dialog_initial_dir(),
        )
        if not folder:
            return
        self._remember_dir(folder)
        self._watch_folder = str(folder)
        self._watch_polling = getattr(self, "_watch_polling", False)
        already = getattr(self, "_watch_thread", None)
        if already and already.is_alive():
            self._log_op(f"Автомониторинг уже запущен для: {folder}")
            messagebox.showinfo("Автомониторинг",
                                "Наблюдение уже работает для этой/другой папки.")
            return
        # спрашиваем про автопечать ДО запуска потока
        autoprint = messagebox.askyesno(
            "Автомониторинг",
            "Печатать этикетки автоматически после конвертации нового PDF?\n\n"
            "Печать пойдёт с текущими настройками вкладки «Этикетки DataMatrix» "
            "(размер, группа, поля, расположение кода).\n\n"
            "Если выбрать «Нет» — новый PDF только конвертируется в CSV.",
        )
        self._watch_autoprint = bool(autoprint)
        # запуск фонового потока
        import threading as _th
        self._watch_stop = threading.Event()
        self._watch_processed: set[tuple[str, float]] = set()
        self._watch_thread = _th.Thread(
            target=self._watch_loop, args=(folder,), daemon=True)
        self._watch_thread.start()
        extra = "\nПосле конвертации PDF отправляется на печать." if self._watch_autoprint else ""
        self._log_op(f"Автомониторинг запущен: {folder} (новые PDF → CSV){extra}")
        msg = (f"Отслеживаю папку:\n{folder}\n\n"
               "Как только в неё попадёт новый PDF — он автоматически "
               "конвертируется в CSV рядом."
               + (("\n\nЭтикетки автоматически отправляются на печать с текущими "
                   "настройками вкладки «Этикетки DataMatrix».") if self._watch_autoprint else "")
               + "\n\nРаботает, пока программа открыта.\n"
               "Чтобы остановить — выберите «Инструменты → Остановить автомониторинг».")
        messagebox.showinfo("Автомониторинг", msg)

    def _watch_folder_stop(self) -> None:
        """Останавливает фоновый мониторинг папки."""
        if getattr(self, "_watch_thread", None) and self._watch_thread.is_alive():
            getattr(self, "_watch_stop", threading.Event()).set()
            self._watch_thread.join(timeout=2)
        self._log_op("Автомониторинг остановлен")
        messagebox.showinfo("Автомониторинг", "Наблюдение за папкой остановлено.")

    def _watch_loop(self, folder: str) -> None:
        """Фоновая проверка папки на новые PDF (раз в 3 секунды)."""
        import time as _t
        from converter import convert_pdf
        stop = getattr(self, "_watch_stop", threading.Event())
        processed = getattr(self, "_watch_processed", set())
        seen: set[tuple[str, float]] = set(getattr(self, "_watch_processed", set()))
        while not stop.is_set():
            try:
                for p in Path(folder).glob("**/*.pdf"):
                    key = (str(p), p.stat().st_mtime)
                    if key in seen:
                        continue
                    seen.add(key)
                    processed.add(key)
                    # ждём мгновение, чтобы файл дописался
                    _t.sleep(0.5)
                    try:
                        out = p.with_suffix(".csv")
                        convert_pdf(
                            p, out,
                            log=None,
                            escape_csv=True,
                        )
                        self.root.after(0, lambda path=str(out):
                                        self._log_op(f"[Авто] PDF → CSV: {path}"))
                        # автопечать: строим PDF этикеток и отправляем на печать
                        # с текущими настройками вкладки «Этикетки DataMatrix»
                        if getattr(self, "_watch_autoprint", False):
                            try:
                                self.root.after(0, lambda _f=str(out):
                                                self._watch_print_csv(_f))
                            except Exception:
                                pass
                    except Exception as exc:
                        self.root.after(0, lambda msg=str(exc):
                                        self._log_op(f"[Авто] Ошибка {p.name}: {msg}"))
            except Exception:
                pass
            # пересобираем seen из processed при каждом цикле
            seen = set(getattr(self, "_watch_processed", set()))
            stop.wait(3)

    def _watch_print_csv(self, csv_path: str) -> None:
        """Печатает этикетки из CSV (автопечать мониторинга).

        Читает настройки текущей вкладки «Этикетки DataMatrix», генерирует
        PDF во временный файл и отправляет его на печать. Вызывается в
        главном потоке через root.after из _watch_loop."""
        from converter import generate_label_pdf, print_pdf_windows
        import tempfile

        try:
            if not csv_path or not Path(csv_path).is_file():
                return
            if getattr(self, "_generating", False):
                self._log_op(f"[Авто] Пропуск печати {Path(csv_path).name}: занято")
                return
            try:
                size_w, size_h = self._parse_label_size(self.dm_label_size_var.get())
            except ValueError:
                size_w, size_h = 25.0, 25.0
            settings = {
                "heading": self.dm_name_var.get().strip(),
                "production_date": self.dm_date_var.get().strip(),
                "expiry": self.dm_expiry_var.get().strip(),
                "batch": self.dm_batch_var.get().strip(),
                "show_date": bool(self.dm_show_date_var.get()),
                "show_expiry": bool(self.dm_show_expiry_var.get()),
                "show_batch": bool(self.dm_show_batch_var.get()),
                "show_code": bool(self.dm_show_code_var.get()),
                "use_short": bool(self.dm_show_short_var.get()),
                "code_pos": self._code_pos_value(),
                "scale": self._dm_scale_for(size_w),
            }
            tmp_pdf = Path(tempfile.gettempdir()) / "delfin_dm_autoprint.pdf"
            if tmp_pdf.exists():
                tmp_pdf.unlink()
            with open(csv_path, "r", encoding="utf-8-sig") as fh:
                csv_text = fh.read()
            pages, err, _save = generate_label_pdf(
                csv_text, tmp_pdf,
                label_w_mm=size_w, label_h_mm=size_h,
                heading=settings["heading"],
                production_date=settings["production_date"],
                expiry=settings["expiry"],
                batch=settings["batch"],
                show_date=settings["show_date"],
                show_expiry=settings["show_expiry"],
                show_batch=settings["show_batch"],
                show_code=settings["show_code"],
                use_short=settings["use_short"],
                scale=settings["scale"],
                code_pos=settings["code_pos"],
            )
            if err and pages == 0:
                self._log_op(f"[Авто] Ошибка печати {Path(csv_path).name}: {err}")
                return
            perr = print_pdf_windows(tmp_pdf)
            if perr:
                self._log_op(f"[Авто] Печать не запущена {Path(csv_path).name}: {perr}")
            else:
                self._log_op(f"[Авто] Напечатано: {pages} этикеток из {Path(csv_path).name}")
        except Exception as exc:  # pragma: no cover - UI-поток
            self._log_op(f"[Авто] Ошибка автопечати: {exc}")

    def _on_close(self) -> None:
        busy = (self.running
                or getattr(self, "_generating", False)
                or getattr(self, "_conv_folder_running", False))
        if busy and not messagebox.askyesno(
            "Выход", "Выполняется операция. Остановить её и закрыть программу?"
        ):
            return
        self._save_config()
        self._stop_com_listener()
        # не даём фоновому планировщику _drain_events перепланироваться
        # после закрытия (иначе возможны срабатывания на полу-разрушенном UI)
        try:
            self._stop_drain_events()
        except Exception:
            pass
        if getattr(self, "_watch_thread", None) and self._watch_thread.is_alive():
            getattr(self, "_watch_stop", threading.Event()).set()
        self.cancel_event.set()
        self.root.destroy()


def _global_excepthook(exc_type, exc_value, exc_tb) -> None:
    """Глобальный перехват необработанных исключений: пишет в лог-файл и во
    вкладку «Журнал», показывает окно с ошибкой и кнопкой «Скопировать»."""
    import traceback as _tb
    import tkinter as _tk
    text = "".join(_tb.format_exception(exc_type, exc_value, exc_tb))
    try:
        with open(log_file_path(), "a", encoding="utf-8") as _fh:
            _fh.write("\n===== НЕОБРАБОТАННАЯ ОШИБКА =====\n" + text + "\n")
    except Exception:
        pass
    # добавляем строку во вкладку «Журнал», если GUI уже существует
    try:
        _app = _active_app()
        if _app is not None:
            _app.root.after(
                0,
                lambda: _app._global_log(
                    "\n===== НЕОБРАБОТАННАЯ ОШИБКА =====\n" + text, "error"))
    except Exception:
        pass
    try:
        root = getattr(_tk._default_root, "winfo_toplevel", lambda: None)()
    except Exception:
        root = None
    win_tk = root if root is not None else _tk.Tk()
    win_tk.withdraw()
    top = _tk.Toplevel(win_tk)
    top.title("Ошибка программы")
    top.transient(win_tk)
    top.grab_set()
    _tk.Label(top, text="Ошибка программы. Подробности ниже — скопируйте их "
                        "и отправьте разработчику:").pack(padx=12, pady=(10, 4))
    txt = _tk.Text(top, width=80, height=12, font=("Consolas", 9))
    txt.insert("1.0", text)
    txt.configure(state="disabled")
    txt.pack(padx=12, pady=4)
    btns = _tk.Frame(top)
    btns.pack(pady=8)
    def _copy() -> None:
        try:
            win_tk.clipboard_clear()
            win_tk.clipboard_append(text)
            _lbl.config(text="Скопировано в буфер обмена.")
        except Exception:
            pass
    _btn = _tk.Button(btns, text="Скопировать ошибку", command=_copy)
    _btn.pack(side="left", padx=6)
    _lbl = _tk.Label(btns, text="")
    _lbl.pack(side="left", padx=6)
    _tk.Button(btns, text="Закрыть", command=top.destroy).pack(side="left", padx=6)
    # окно ошибки — по центру главного окна программы
    _center_window_over(top, root if root is not None else None)
    win_tk.deiconify()

_APP_INSTANCE: "ConverterGui | None" = None


def _active_app() -> "ConverterGui | None":
    """Возвращает активный экземпляр GUI (для записи во вкладку «Журнал» из
    глобального обработчика ошибок). Может быть None до создания окна."""
    return _APP_INSTANCE


def run_gui() -> None:
    import sys as _sys
    _sys.excepthook = _global_excepthook
    try:
        from tkinterdnd2 import TkinterDnD

        root = TkinterDnD.Tk()
    except Exception:
        root = tk.Tk()
    app = ConverterGui(root)
    global _APP_INSTANCE
    _APP_INSTANCE = app
    root.mainloop()




