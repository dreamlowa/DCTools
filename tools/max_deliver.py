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
import sys
import time

user32 = ctypes.windll.user32
kernel32 = ctypes.windll.kernel32

CF_UNICODETEXT = 13
GMEM_MOVEABLE = 0x0002
SW_RESTORE = 9

kernel32.GlobalAlloc.restype = wt.HGLOBAL
kernel32.GlobalAlloc.argtypes = [wt.UINT, ctypes.c_size_t]
kernel32.GlobalLock.restype = ctypes.c_void_p
kernel32.GlobalLock.argtypes = [wt.HGLOBAL]
kernel32.GlobalUnlock.argtypes = [wt.HGLOBAL]
user32.SetClipboardData.restype = wt.HANDLE
user32.SetClipboardData.argtypes = [wt.UINT, wt.HANDLE]


class RECT(ctypes.Structure):
    _fields_ = [
        ("left", wt.LONG),
        ("top", wt.LONG),
        ("right", wt.LONG),
        ("bottom", wt.LONG),
    ]


def find_window() -> int:
    """HWND главного окна MultiTool (Electron, класс Chrome_WidgetWin_1)."""
    hwnd = user32.FindWindowW("Chrome_WidgetWin_1", "MultiTool")
    if hwnd:
        return int(hwnd)
    return 0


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
    """Кликает в строку ввода внизу окна (центр правой части)."""
    rect = RECT()
    user32.GetWindowRect(hwnd, ctypes.byref(rect))
    width = rect.right - rect.left
    height = rect.bottom - rect.top
    x = rect.left + int(width * 0.60)
    y = rect.top + int(height * 0.915)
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


def paste_and_send() -> None:
    """Ctrl+V, затем Enter."""
    _key_down(0x11)  # Ctrl
    time.sleep(0.05)
    _key_down(0x56)  # V
    time.sleep(0.05)
    _key_up(0x56)
    _key_up(0x11)
    time.sleep(0.4)
    _key_down(0x0D)  # Enter
    time.sleep(0.05)
    _key_up(0x0D)


def deliver(text: str) -> bool:
    """Вставляет текст задания в чат MultiTool и отправляет сообщение."""
    text = (text or "").strip()
    if not text:
        return False
    hwnd = find_window()
    if not hwnd:
        return False
    if not activate(hwnd):
        return False
    click_input(hwnd)
    if not set_clipboard(text):
        return False
    time.sleep(0.15)
    paste_and_send()
    return True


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
