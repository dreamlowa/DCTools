"""Пути и имена файлов приложения — без привязки к UI-библиотеке.

Нужны и старому Tk-интерфейсу, и новому Qt, поэтому вынесены отдельно.
"""
from __future__ import annotations

import sys
from pathlib import Path

CONFIG_NAME = "DCTools_config.json"
LOG_NAME = "DCTools_log.txt"
LEGACY_CONFIG_NAME = "PDFDataMatrixToCSV_config.json"
LEGACY_LOG_NAME = "PDFDataMatrixToCSV_log.txt"


def app_base_dir() -> Path:
    if getattr(sys, "frozen", False):
        return Path(sys.executable).resolve().parent
    return Path(__file__).resolve().parent


def config_path() -> Path:
    return app_base_dir() / CONFIG_NAME


def log_file_path() -> Path:
    return app_base_dir() / LOG_NAME


def migrate_legacy_files() -> None:
    base = app_base_dir()
    for old_name, new_name in (
        (LEGACY_CONFIG_NAME, CONFIG_NAME),
        (LEGACY_LOG_NAME, LOG_NAME),
    ):
        old = base / old_name
        new = base / new_name
        if old.is_file() and not new.exists():
            try:
                old.rename(new)
            except OSError:
                pass
