"""Читает ProductVersion из ресурса Windows EXE и печатает его.

Нужен build_exe.ps1: PowerShell/.NET на Python-сборках PyInstaller иногда
возвращает пустые VersionInfo, а WinAPI VerQueryValue читает корректно.

Запуск: python tools/exe_version.py dist\\DCTools.exe
Код возврата 0 — версия напечатана, иначе ошибка.
"""
from __future__ import annotations

import ctypes
import struct
import sys
from ctypes import wintypes


def _read_product_version(path: str) -> str:
    size = ctypes.windll.version.GetFileVersionInfoSizeW(path, None)
    if not size:
        raise RuntimeError("в EXE нет ресурса версии")
    buf = ctypes.create_string_buffer(size)
    if not ctypes.windll.version.GetFileVersionInfoW(path, 0, size, buf):
        raise RuntimeError("не удалось прочитать ресурс версии")

    ptr = ctypes.c_void_p()
    length = wintypes.UINT()
    if not ctypes.windll.version.VerQueryValueW(
        buf, r"\VarFileInfo\Translation", ctypes.byref(ptr), ctypes.byref(length)
    ) or not ptr.value or length.value < 4:
        raise RuntimeError("не найдена таблица Translation")

    lang, codepage = struct.unpack("HH", ctypes.string_at(ptr.value, 4))
    query = f"\\StringFileInfo\\{lang:04x}{codepage:04x}\\ProductVersion"
    if not ctypes.windll.version.VerQueryValueW(
        buf, query, ctypes.byref(ptr), ctypes.byref(length)
    ) or not ptr.value:
        raise RuntimeError("не найдено поле ProductVersion")
    return ctypes.wstring_at(ptr.value)


def main() -> int:
    if len(sys.argv) < 2:
        print("usage: exe_version.py <path-to-exe>", file=sys.stderr)
        return 2
    try:
        print(_read_product_version(sys.argv[1]))
        return 0
    except Exception as exc:  # noqa: BLE001 - CLI-утилита
        print(f"ERROR: {exc}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
