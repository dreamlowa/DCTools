"""Доставка задания из MAX в чат MultiTool через UI-автоматизацию.

Находит окно MultiTool, активирует его, кликает в строку ввода, вставляет
текст из буфера обмена (Ctrl+V) и нажимает Enter. Так задание, пришедшее в
MAX, появляется в чате MultiTool как обычное сообщение и запускает ассистента.

Запуск вручную (для проверки):
    .\\.venv-build\\Scripts\\python.exe tools\\max_deliver.py "[MAX] проверка"
"""

from __future__ import annotations

import ctypes
import ctypes.wintypes as wt
import json
import os
import sqlite3
import subprocess
import sys
import time
import urllib.parse
from pathlib import Path

user32 = ctypes.windll.user32
kernel32 = ctypes.windll.kernel32

CF_UNICODETEXT = 13
GMEM_MOVEABLE = 0x0002
SW_RESTORE = 9
PROCESS_QUERY_LIMITED_INFORMATION = 0x1000


def _enable_dpi_awareness() -> None:
    """Без DPI-осведомлённости GetWindowRect/SetCursorPos работают в
    виртуальных координатах (при масштабе 125% окно 1662×1040 выглядит как
    1330×832), и клик в 93% высоты промахивается мимо поля ввода."""
    try:
        ctypes.windll.shcore.SetProcessDpiAwareness(2)
        return
    except Exception:
        pass
    try:
        user32.SetProcessDPIAware()
    except Exception:
        pass


_enable_dpi_awareness()

kernel32.GlobalAlloc.restype = wt.HGLOBAL
kernel32.GlobalAlloc.argtypes = [wt.UINT, ctypes.c_size_t]
kernel32.GlobalLock.restype = ctypes.c_void_p
kernel32.GlobalLock.argtypes = [wt.HGLOBAL]
kernel32.GlobalUnlock.argtypes = [wt.HGLOBAL]
kernel32.OpenProcess.restype = wt.HANDLE
kernel32.OpenProcess.argtypes = [wt.DWORD, wt.BOOL, wt.DWORD]
kernel32.QueryFullProcessImageNameW.restype = wt.BOOL
kernel32.QueryFullProcessImageNameW.argtypes = [
    wt.HANDLE,
    wt.DWORD,
    wt.LPWSTR,
    ctypes.POINTER(wt.DWORD),
]
kernel32.CloseHandle.restype = wt.BOOL
kernel32.CloseHandle.argtypes = [wt.HANDLE]
user32.SetClipboardData.restype = wt.HANDLE
user32.SetClipboardData.argtypes = [wt.UINT, wt.HANDLE]
user32.GetWindowThreadProcessId.argtypes = [wt.HWND, ctypes.POINTER(wt.DWORD)]
user32.GetWindowRect.argtypes = [wt.HWND, ctypes.c_void_p]
user32.IsWindowVisible.argtypes = [wt.HWND]
user32.GetClassNameW.argtypes = [wt.HWND, wt.LPWSTR, ctypes.c_int]
user32.GetWindowTextW.argtypes = [wt.HWND, wt.LPWSTR, ctypes.c_int]
user32.EnumWindows.argtypes = [ctypes.c_void_p, wt.LPARAM]
user32.SendInput.argtypes = [wt.UINT, ctypes.c_void_p, ctypes.c_int]
user32.SendInput.restype = wt.UINT

INPUT_KEYBOARD = 1
KEYEVENTF_KEYUP = 0x0002
KEYEVENTF_UNICODE = 0x0004
VK_RETURN = 0x0D
ULONG_PTR = ctypes.c_size_t


class KEYBDINPUT(ctypes.Structure):
    _fields_ = [
        ("wVk", wt.WORD),
        ("wScan", wt.WORD),
        ("dwFlags", wt.DWORD),
        ("time", wt.DWORD),
        ("dwExtraInfo", ULONG_PTR),
    ]


class MOUSEINPUT(ctypes.Structure):
    _fields_ = [
        ("dx", wt.LONG),
        ("dy", wt.LONG),
        ("mouseData", wt.DWORD),
        ("dwFlags", wt.DWORD),
        ("time", wt.DWORD),
        ("dwExtraInfo", ULONG_PTR),
    ]


class INPUT_UNION(ctypes.Union):
    _fields_ = [("ki", KEYBDINPUT), ("mi", MOUSEINPUT)]


class INPUT(ctypes.Structure):
    _anonymous_ = ("u",)
    _fields_ = [("type", wt.DWORD), ("u", INPUT_UNION)]


class RECT(ctypes.Structure):
    _fields_ = [
        ("left", wt.LONG),
        ("top", wt.LONG),
        ("right", wt.LONG),
        ("bottom", wt.LONG),
    ]


def _process_image_path(pid: int) -> str:
    handle = kernel32.OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, False, pid)
    if not handle:
        return ""
    try:
        buffer = ctypes.create_unicode_buffer(1024)
        size = wt.DWORD(len(buffer))
        if kernel32.QueryFullProcessImageNameW(handle, 0, buffer, ctypes.byref(size)):
            return buffer.value
    finally:
        kernel32.CloseHandle(handle)
    return ""


def _process_image_name(pid: int) -> str:
    return os.path.basename(_process_image_path(pid))


def find_window() -> int:
    """HWND главного окна MultiTool (Electron, класс Chrome_WidgetWin_1).

    Заголовок окна может быть локализован («Мультитул»), поэтому ищем видимое
    окно Electron по имени процесса MultiTool.exe, а не по заголовку.
    """
    candidates: list[tuple[int, int]] = []
    callback_type = ctypes.WINFUNCTYPE(wt.BOOL, wt.HWND, wt.LPARAM)

    def callback(hwnd, _lparam):
        if not user32.IsWindowVisible(hwnd):
            return True
        class_name = ctypes.create_unicode_buffer(256)
        user32.GetClassNameW(hwnd, class_name, 256)
        if class_name.value != "Chrome_WidgetWin_1":
            return True
        pid = wt.DWORD()
        user32.GetWindowThreadProcessId(hwnd, ctypes.byref(pid))
        if not _process_image_name(pid.value).lower().startswith("multitool"):
            return True
        rect = RECT()
        if not user32.GetWindowRect(hwnd, ctypes.byref(rect)):
            return True
        area = max(0, rect.right - rect.left) * max(0, rect.bottom - rect.top)
        if area > 0:
            candidates.append((area, int(hwnd)))
        return True

    callback_ref = callback_type(callback)
    user32.EnumWindows(
        ctypes.cast(callback_ref, ctypes.c_void_p),
        0,
    )
    if not candidates:
        return 0
    candidates.sort(reverse=True)
    return candidates[0][1]


def activate(hwnd: int) -> bool:
    """Показывает и выводит окно на передний план."""
    if user32.IsIconic(hwnd):
        user32.ShowWindow(hwnd, SW_RESTORE)
    user32.ShowWindow(hwnd, SW_RESTORE)
    # Трюк: нажатие Alt снимает ограничение Windows на смену фокуса.
    user32.keybd_event(0x12, 0, 0, 0)
    user32.keybd_event(0x12, 0, 2, 0)
    time.sleep(0.1)
    fg = user32.GetForegroundWindow()
    if fg != hwnd:
        fg_tid = user32.GetWindowThreadProcessId(fg, None)
        cur_tid = kernel32.GetCurrentThreadId()
        user32.AttachThreadInput(cur_tid, fg_tid, True)
        user32.SetForegroundWindow(hwnd)
        user32.AttachThreadInput(cur_tid, fg_tid, False)
    time.sleep(0.3)
    return int(user32.GetForegroundWindow()) == int(hwnd)


def click_input(hwnd: int) -> None:
    """Кликает в строку ввода внизу чата.

    Правая панель MultiTool (файлы/агенты/редактор) может занимать до
    половины окна, поэтому центр окна (0.60) попадает в неё. Поле ввода
    чата начинается сразу справа от бокового меню и при ширине 1600+ px
    надёжно находится около 31% ширины окна.
    """
    rect = RECT()
    user32.GetWindowRect(hwnd, ctypes.byref(rect))
    width = rect.right - rect.left
    height = rect.bottom - rect.top
    x = rect.left + int(width * 0.40)
    y = rect.top + int(height * 0.90)
    user32.SetCursorPos(x, y)
    time.sleep(0.08)
    user32.mouse_event(0x0002, 0, 0, 0, 0)  # левая кнопка вниз
    time.sleep(0.05)
    user32.mouse_event(0x0004, 0, 0, 0, 0)  # левая кнопка вверх
    time.sleep(0.2)


def set_clipboard(text: str) -> bool:
    data = ctypes.create_unicode_buffer(text)
    size = ctypes.sizeof(data)
    handle = kernel32.GlobalAlloc(GMEM_MOVEABLE, size)
    if not handle:
        return False
    pointer = kernel32.GlobalLock(handle)
    if not pointer:
        return False
    ctypes.memmove(pointer, data, size)
    kernel32.GlobalUnlock(handle)
    if not user32.OpenClipboard(None):
        return False
    try:
        user32.EmptyClipboard()
        user32.SetClipboardData(CF_UNICODETEXT, handle)
    finally:
        user32.CloseClipboard()
    return True


def _key_down(vk: int) -> None:
    user32.keybd_event(vk, 0, 0, 0)


def _key_up(vk: int) -> None:
    user32.keybd_event(vk, 0, 2, 0)


def _send_inputs(inputs: list[INPUT]) -> None:
    if not inputs:
        return
    array = (INPUT * len(inputs))(*inputs)
    sent = user32.SendInput(len(inputs), array, ctypes.sizeof(INPUT))
    if sent != len(inputs):
        raise OSError(f"SendInput отправил {sent} из {len(inputs)} событий")


def _key_input(vk: int = 0, scan: int = 0, flags: int = 0) -> INPUT:
    return INPUT(
        type=INPUT_KEYBOARD,
        u=INPUT_UNION(ki=KEYBDINPUT(vk, scan, flags, 0, 0)),
    )


def type_and_send(text: str) -> None:
    """Набирает текст в поле ввода (без плашки вставки) и жмёт Enter."""
    flat = text.replace("\r", " ").replace("\n", " ")
    data = flat.encode("utf-16-le")
    batch: list[INPUT] = []
    for index in range(0, len(data), 2):
        unit = int.from_bytes(data[index:index + 2], "little")
        batch.append(_key_input(scan=unit, flags=KEYEVENTF_UNICODE))
        batch.append(
            _key_input(scan=unit, flags=KEYEVENTF_UNICODE | KEYEVENTF_KEYUP)
        )
        if len(batch) >= 80:
            _send_inputs(batch)
            batch.clear()
            time.sleep(0.01)
    _send_inputs(batch)
    time.sleep(0.25)
    scan = user32.MapVirtualKeyW(VK_RETURN, 0)
    _send_inputs([_key_input(vk=VK_RETURN, scan=scan)])
    _send_inputs([_key_input(vk=VK_RETURN, scan=scan, flags=KEYEVENTF_KEYUP)])


def _target_session() -> tuple[str, str] | None:
    """Находит основной чат проекта DMTools (независимо от открытого чата)."""
    db = Path(os.path.expanduser("~")) / ".local/share/gigatool/opencode.db"
    if not db.is_file():
        return None
    project_dir = Path(__file__).resolve().parents[1]
    target_key = os.path.normcase(os.path.normpath(str(project_dir)))
    try:
        con = sqlite3.connect("file:" + str(db) + "?mode=ro", uri=True)
        rows = con.execute(
            "select id, directory from session "
            "where parent_id is null and time_archived is null "
            "order by time_updated desc"
        )
        for session_id, directory in rows:
            if not directory:
                continue
            key = os.path.normcase(os.path.normpath(str(directory)))
            if key == target_key:
                con.close()
                return str(session_id), str(directory)
        con.close()
    except Exception:
        pass
    return None


def _window_title(hwnd: int) -> str:
    buffer = ctypes.create_unicode_buffer(512)
    user32.GetWindowTextW(hwnd, buffer, 512)
    return buffer.value.strip()


def _session_title(session_id: str) -> str:
    db = Path(os.path.expanduser("~")) / ".local/share/gigatool/opencode.db"
    if not db.is_file():
        return ""
    try:
        con = sqlite3.connect("file:" + str(db) + "?mode=ro", uri=True)
        row = con.execute(
            "select title from session where id = ?", (session_id,)
        ).fetchone()
        con.close()
        if row and row[0]:
            return str(row[0]).strip()
    except Exception:
        pass
    return ""


def _main_window_pid(hwnd: int) -> int:
    pid = wt.DWORD()
    user32.GetWindowThreadProcessId(hwnd, ctypes.byref(pid))
    return int(pid.value)


def _focus_window(hwnd: int) -> int:
    user32.ShowWindow(hwnd, SW_RESTORE)
    worker = user32.GetWindow(hwnd, 6)  # GW_ENABLEDPOPUP
    target = int(worker) if worker else int(hwnd)
    fg = user32.GetForegroundWindow()
    if fg != target:
        fg_tid = user32.GetWindowThreadProcessId(fg, None)
        cur_tid = kernel32.GetCurrentThreadId()
        target_tid = user32.GetWindowThreadProcessId(target, None)
        user32.AttachThreadInput(cur_tid, fg_tid, True)
        user32.AttachThreadInput(cur_tid, target_tid, True)
        user32.BringWindowToTop(target)
        user32.SetForegroundWindow(target)
        user32.SetFocus(target)
        user32.AttachThreadInput(cur_tid, target_tid, False)
        user32.AttachThreadInput(cur_tid, fg_tid, False)
    time.sleep(0.3)
    return target if int(user32.GetForegroundWindow()) == target else hwnd


def _deep_link_uri(directory: str, session_id: str) -> str:
    query = urllib.parse.urlencode({"directory": directory, "session": session_id})
    return f"multitool://open-session?{query}"


def _open_chat_via_exe(exe: str, uri: str) -> bool:
    try:
        subprocess.Popen(
            [exe, uri],
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            creationflags=getattr(subprocess, "DETACHED_PROCESS", 0),
        )
        return True
    except Exception:
        return False


def _route_stamp(directory: str) -> tuple[str, int] | None:
    """Возвращает (session_id, at) последнего открытого чата проекта из состояния UI."""
    state = Path(os.environ.get("APPDATA", "")) / "ai.gigatool.desktop" / "opencode.global.dat"
    if not state.is_file():
        return None
    try:
        raw = json.loads(state.read_text("utf-8", errors="ignore"))
        page = json.loads(raw.get("layout.page") or "{}")
        sessions = page.get("lastProjectSession") or {}
        target_key = os.path.normcase(os.path.normpath(directory))
        for path, value in sessions.items():
            key = os.path.normcase(os.path.normpath(str(path)))
            if key == target_key and isinstance(value, dict):
                return str(value.get("id") or ""), int(value.get("at") or 0)
    except Exception:
        return None
    return None


def ensure_target_chat(hwnd: int) -> tuple[int, bool]:
    """Открывает нужный чат через deep-link MultiTool, чтобы активный чат не влиял.

    `os.startfile`/Start-Process по протоколу на этом ПК не доводит ссылку до
    уже запущенного MultiTool, поэтому передаём URI прямо в exe: Electron
    получает его в argv, а `second-instance` пересылает в open-session.
    Возвращает True только после подтверждения по заголовку окна, что открыт
    именно целевой чат (иначе текст уйдёт в чужой чат).
    """
    target = _target_session()
    if not target:
        return hwnd, False
    session_id, directory = target
    target_title = _session_title(session_id)

    def on_target(current: int) -> bool:
        return bool(target_title) and _window_title(current) == target_title

    current = find_window()
    if current:
        hwnd = current
    if on_target(hwnd):
        hwnd = _focus_window(hwnd)
        activate(hwnd)
        return hwnd, True

    before = _route_stamp(directory)
    uri = _deep_link_uri(directory, session_id)
    exe = _process_image_path(_main_window_pid(hwnd))
    launched = bool(exe) and _open_chat_via_exe(exe, uri)
    if not launched:
        try:
            os.startfile(uri)  # noqa: S606 - намеренный deep-link MultiTool
            launched = True
        except Exception:
            return hwnd, False

    deadline = time.monotonic() + 12.0
    while time.monotonic() < deadline:
        current = find_window()
        if current:
            hwnd = current
        if target_title:
            if on_target(hwnd):
                time.sleep(0.3)
                hwnd = _focus_window(hwnd)
                activate(hwnd)
                return hwnd, True
        else:
            stamp = _route_stamp(directory)
            if stamp is not None and stamp[0] == session_id and stamp != before:
                break
        time.sleep(0.2)
    if target_title:
        return hwnd, False
    time.sleep(0.3)
    current = find_window()
    if current:
        hwnd = current
    hwnd = _focus_window(hwnd)
    activate(hwnd)
    return hwnd, True


def _session_contains_text(session_id: str, needle: str, since_ms: int) -> bool:
    """Проверяет, что новое сообщение пользователя появилось в нужной сессии."""
    db = Path(os.path.expanduser("~")) / ".local/share/gigatool/opencode.db"
    if not db.is_file():
        return False
    wanted = " ".join(needle.split())[:120].lower()
    if not wanted:
        return False
    try:
        con = sqlite3.connect("file:" + str(db) + "?mode=ro", uri=True)
        rows = con.execute(
            "select p.data, m.data from part p "
            "left join message m on m.id = p.message_id "
            "where p.session_id = ? and p.time_created >= ? "
            "order by p.time_created desc limit 120",
            (session_id, int(since_ms)),
        )
        for raw, message_raw in rows:
            if message_raw:
                try:
                    message = json.loads(str(message_raw))
                    if str(message.get("role") or "") != "user":
                        continue
                except Exception:
                    continue
            text = str(raw)
            try:
                obj = json.loads(text)
                if isinstance(obj, dict) and str(obj.get("type")) == "text":
                    text = str(obj.get("text") or "")
            except Exception:
                pass
            if wanted in " ".join(text.split()).lower():
                con.close()
                return True
        con.close()
    except Exception:
        pass
    return False


def deliver(text: str) -> bool:
    """Открывает чат DMTools, набирает текст задания и проверяет доставку в БД."""
    text = (text or "").strip()
    if not text:
        return False
    target = _target_session()
    if not target:
        return False
    session_id, _directory = target
    hwnd = find_window()
    if not hwnd:
        return False
    if not activate(hwnd):
        return False
    hwnd, switched = ensure_target_chat(hwnd)
    if not switched:
        return False
    if not activate(hwnd):
        return False
    click_input(hwnd)
    time.sleep(0.2)
    started_ms = int(time.time() * 1000) - 500
    type_and_send(text)
    deadline = time.monotonic() + 8.0
    while time.monotonic() < deadline:
        if _session_contains_text(session_id, text, started_ms):
            return True
        time.sleep(0.3)
    return False


def main() -> int:
    text = sys.argv[1] if len(sys.argv) > 1 else ""
    if not text:
        print("Нужен текст сообщения.", file=sys.stderr)
        return 2
    if deliver(text):
        print("Доставлено в MultiTool.")
        return 0
    print("Не удалось доставить (окно MultiTool не найдено или неактивно).",
          file=sys.stderr)
    return 1


if __name__ == "__main__":
    sys.exit(main())
