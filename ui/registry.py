"""Служебные операции Windows для Qt-версии."""
from __future__ import annotations

import sys
from pathlib import Path

from version import APP_VERSION

APP_ID = "{9F4E2C1A-5B31-4C8E-9A2D-7F3B2C0A6D11}"


def refresh_uninstall_entry() -> None:
    """Обновляет версию и иконку в «Удаление программ» при каждом запуске."""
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
    subkeys = [
        rf"Software\Microsoft\Windows\CurrentVersion\Uninstall\{APP_ID}_is1",
        rf"Software\Microsoft\Windows\CurrentVersion\Uninstall\{APP_ID}",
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
