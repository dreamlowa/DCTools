"""Единая папка сохранения результатов во всём приложении.

По умолчанию файлы сохраняются в «Загрузки». Если пользователь выбрал другую
папку (в шапке окна или в диалоге сохранения), она запоминается в конфиге
(ключ ``output_dir``) и используется дальше.
"""
from __future__ import annotations

from pathlib import Path

from ui.settings import Settings


def downloads_dir() -> Path:
    """Папка «Загрузки», а если её нет — «Документы» или домашняя."""
    downloads = Path.home() / "Downloads"
    if downloads.is_dir():
        return downloads
    docs = Path.home() / "Documents"
    return docs if docs.is_dir() else Path.home()


def output_dir(settings: Settings) -> Path:
    """Папка сохранения: выбранная пользователем, иначе «Загрузки»."""
    saved = settings.get("output_dir")
    if isinstance(saved, str) and saved.strip() and Path(saved).is_dir():
        return Path(saved)
    return downloads_dir()


def set_output_dir(settings: Settings, folder: str | Path) -> None:
    """Запоминает выбранную папку сохранения в конфиге."""
    text = str(folder).strip()
    if text and Path(text).is_dir():
        settings.store({"output_dir": text})


def default_output(settings: Settings, name: str) -> Path:
    """Путь по умолчанию: папка сохранения + имя файла."""
    return output_dir(settings) / name
