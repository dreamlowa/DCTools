"""Ссылка на установщик Rust-версии DCTools.

Чистая логика без Tk: читает `update-rust.json` из ветки `rust-3.0`, проверяет
поля и возвращает версию, прямую ссылку и примечания. При любой ошибке
отдаёт запасную ссылку на последний релиз, чтобы кнопка не «умирала».
"""

from __future__ import annotations

import json
import urllib.request

RUST_MANIFEST_URL = (
    "https://raw.githubusercontent.com/dreamlowa/DCTools/rust-3.0/update-rust.json"
)
FALLBACK_INSTALLER_URL = (
    "https://github.com/dreamlowa/DCTools/releases/latest/download/"
    "dctools-rust_setup.exe"
)


def parse_rust_manifest(text: str) -> dict:
    """Разбирает и проверяет манифест Rust-версии.

    Возвращает словарь `version`, `url`, `notes`; бросает ValueError,
    если версия пустая или ссылка не похожа на установщик.
    """
    data = json.loads(text)
    if not isinstance(data, dict):
        raise ValueError("манифест должен быть объектом JSON")
    version = str(data.get("version") or "").strip()
    url = str(data.get("url") or "").strip()
    notes = str(data.get("notes") or "").strip()
    if not version:
        raise ValueError("в манифесте нет версии")
    if not (url.startswith("https://") or url.startswith("http://")):
        raise ValueError("ссылка на установщик должна быть http(s)")
    if not url.lower().split("?")[0].endswith(".exe"):
        raise ValueError("ссылка должна вести на .exe")
    return {"version": version, "url": url, "notes": notes}


def fetch_rust_release(timeout: float = 10.0, opener=None) -> dict:
    """Читает манифест Rust-версии; при сбое — запасная ссылка.

    `opener` подменяется в тестах; по умолчанию urllib.request.urlopen.
    """
    opener = opener or urllib.request.urlopen
    try:
        with opener(RUST_MANIFEST_URL, timeout=timeout) as response:
            text = response.read().decode("utf-8")
        info = parse_rust_manifest(text)
    except Exception:
        return {
            "version": "",
            "url": FALLBACK_INSTALLER_URL,
            "notes": "",
            "from_manifest": False,
        }
    info["from_manifest"] = True
    return info
