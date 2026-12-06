"""Чтение и запись настроек приложения в тот же JSON, что использует Tk-версия.

Qt-интерфейс пишет только свои ключи (точечное обновление), чтобы не потереть
остальные настройки, сохранённые старой версией.
"""
from __future__ import annotations

import json
import os
import tempfile
from pathlib import Path
from typing import Any

from app_paths import config_path, migrate_legacy_files


def load_config() -> dict[str, Any]:
    migrate_legacy_files()
    try:
        with open(config_path(), "r", encoding="utf-8") as fh:
            data = json.load(fh)
    except (OSError, ValueError):
        return {}
    return data if isinstance(data, dict) else {}


def save_patch(updates: dict[str, Any]) -> None:
    data = load_config()
    data.update(updates)
    path = config_path()
    try:
        fd, tmp_name = tempfile.mkstemp(
            prefix=path.name + ".", suffix=".tmp", dir=str(path.parent)
        )
        with os.fdopen(fd, "w", encoding="utf-8") as fh:
            json.dump(data, fh, ensure_ascii=False, indent=2)
        os.replace(tmp_name, path)
    except OSError:
        try:
            with open(path, "w", encoding="utf-8") as fh:
                json.dump(data, fh, ensure_ascii=False, indent=2)
        except OSError:
            pass


DM_DEFAULTS: dict[str, Any] = {
    "dm_label_size": "25 × 25",
    "dm_group": "— без группы —",
    "dm_code_pos": "По центру",
    "dm_show_date": True,
    "dm_show_expiry": True,
    "dm_show_batch": True,
    "dm_show_code": True,
    "dm_show_name": True,
    "dm_show_ki": True,
    "dm_ki_text": "",
    "dm_show_short": False,
    "dm_bold_name": False,
    "dm_bold_date": False,
    "dm_bold_expiry": False,
    "dm_bold_batch": False,
    "dm_bold_code": False,
    "dm_size_name": "",
    "dm_size_date": "",
    "dm_size_expiry": "",
    "dm_size_batch": "",
    "dm_size_code": "",
    "dm_date_format": "ММ.ГГГГ",
    "dm_expiry_format": "ММ.ГГГГ",
}


class Settings:
    def __init__(self) -> None:
        self._data = load_config()

    def get(self, key: str, default: Any = None) -> Any:
        return self._data.get(key, default)

    def dm_defaults(self) -> dict[str, Any]:
        return {k: self._data.get(k, v) for k, v in DM_DEFAULTS.items()}

    def profiles(self) -> dict[str, Any]:
        value = self._data.get("profiles")
        return value if isinstance(value, dict) else {}

    def store(self, updates: dict[str, Any]) -> None:
        self._data.update(updates)
        save_patch(updates)

    def store_dm(self, updates: dict[str, Any]) -> None:
        self.store(updates)

    def remember_dir(self, path: str) -> None:
        if path and Path(path).is_dir():
            self.store({"last_dir": path})
