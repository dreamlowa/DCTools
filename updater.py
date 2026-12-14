"""Самообновление приложения.

Механизм: программа обращается к манифесту обновлений на GitHub
(адрес задаётся в константах). Эталонный манифест выглядит так:

    {
      "version": "1.5.0",
      "url": "https://github.com/USER/REPO/releases/download/v1.5.0/DCTools.exe",
      "notes": "Краткое описание изменений"
    }

Если версия из манифеста выше текущей (APP_VERSION), программа предлагает
обновление. Обновление выполняется вспомогательным процессом (helper),
который скачивает новый EXE, ждёт закрытия основного приложения,
подменяет файл и перезапускает приложение.
"""
from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
import urllib.request
from pathlib import Path

from version import APP_VERSION

# Адрес манифеста обновлений на GitHub. Замените на фактический URL.
UPDATE_MANIFEST_URL = (
    "https://raw.githubusercontent.com/dreamlowa/DCTools/main/update.json"
)
# Страница загрузки: открывается, если автообновление не удалось
RELEASE_PAGE_URL = "https://github.com/dreamlowa/DCTools/releases/latest"
# Имя вспомогательного помощника обновления (собирается отдельно в EXE)
UPDATER_HELPER = "updater_helper.exe"


def parse_version(v: str) -> tuple[int, int, int]:
    """Разбирает строку версии 'X.Y.Z' в кортеж целых чисел."""
    parts = (v or "").strip().split(".")
    nums: list[int] = []
    for p in parts[:3]:
        try:
            nums.append(int(p))
        except ValueError:
            nums.append(0)
    while len(nums) < 3:
        nums.append(0)
    return (nums[0], nums[1], nums[2])


def is_newer(latest: str, current: str) -> bool:
    """True, если latest строго новее current."""
    return parse_version(latest) > parse_version(current)


def manifest_url() -> str:
    """Адрес манифеста; переменная окружения нужна для проверки обновления."""
    return os.environ.get("DCTOOLS_UPDATE_MANIFEST") or UPDATE_MANIFEST_URL


def fetch_manifest(timeout: int = 15) -> dict | None:
    """Скачивает манифест обновлений с GitHub. Возвращает dict или None."""
    try:
        req = urllib.request.Request(
            manifest_url(), headers={"User-Agent": "dctools-updater"}
        )
        with urllib.request.urlopen(req, timeout=timeout) as resp:
            data = json.loads(resp.read().decode("utf-8-sig"))
        if "version" in data and "url" in data:
            return data
        return None
    except Exception:
        return None


def check_for_update(manifest: dict | None = None) -> dict:
    """Проверяет, доступно ли обновление.

    Возвращает dict вида:
      {"status": "ok", "update": {...} | None, "current": "1.8.2",
       "latest": "1.8.2" | None}
    либо {"status": "error", "message": "..."} при сбое сети/разбора.

    Ключ "update" содержит манифест, только если найдена более новая версия.
    """
    m = manifest if manifest is not None else fetch_manifest()
    if not m:
        return {
            "status": "error",
            "message": "Не удалось получить данные об обновлениях. "
                       "Проверьте подключение к интернету и попробуйте снова.",
        }
    latest = m.get("version", "")
    current = APP_VERSION
    if is_newer(latest, current):
        return {"status": "ok", "update": m, "current": current, "latest": latest}
    return {"status": "ok", "update": None, "current": current, "latest": latest}



def fix_shortcut_at_startup() -> None:
    """Renames App Start-Menu/Desktop shortcuts to 'DC Tools' on first run.

    Runs inside the app at startup so the rename happens even for users who
    updated from an old version whose updater_helper had no rename logic.
    Non-fatal on any error."""
    import subprocess
    target = str(Path(sys.executable).resolve())
    new_name = "DC Tools"
    home = Path(os.path.expanduser("~"))
    candidates = [
        home / "Desktop",
        Path(os.environ.get("USERPROFILE", str(home))) / "Desktop",
        Path(os.environ.get("APPDATA", "")) / "Microsoft" / "Windows" / "Start Menu" / "Programs",
    ]
    found_old = False
    for folder in candidates:
        if not folder.is_dir():
            continue
        try:
            lnks = list(folder.glob("*.lnk"))
        except Exception:
            continue
        for lnk in lnks:
            lname = lnk.stem.lower()
            # Историческое имя DMTools/Delfin: ловим старые ярлыки при обновлении.
            if "dmtools" in lname or "delfin" in lname:
                found_old = True
                try:
                    lnk.unlink()
                except Exception:
                    pass
    if found_old or "DMTools" in Path(sys.executable).name:
        script = (
            "try{$sh=New-Object -ComObject WScript.Shell;$s=$sh.CreateShortcut($args[0]);"
            "$s.TargetPath=$args[1];$s.WorkingDirectory=Split-Path $args[1];"
            "$s.IconLocation=$args[1]+',0';$s.Save();exit 0}catch{exit 1}"
        )
        for folder in candidates:
            if not folder.is_dir():
                continue
            try:
                lnk_path = str(folder / (new_name + ".lnk"))
                subprocess.run(
                    ["powershell", "-NoProfile", "-NonInteractive",
                     "-Command", script, lnk_path, target],
                    creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
                    timeout=30,
                )
            except Exception:
                continue

def app_exe_path() -> Path:
    """Путь к главному исполняемому файлу приложения."""
    return Path(sys.executable).resolve()


def helper_exe_path() -> Path | None:
    """Путь к вспомогательному обновлятору.

    Сначала берём helper, встроенный в EXE (`_MEIPASS`): он гарантированно
    той же версии, что и программа. Копируем его в стабильную временную
    папку под именем с версией — чтобы не запускать старый код. Прежний
    `updater_helper.exe` рядом с программой (от старых установок) может не
    понимать новые аргументы, поэтому он используется только как запасной
    вариант, если встроенного нет.
    """
    app_dir = Path(sys.executable).resolve().parent
    base = Path(getattr(sys, "_MEIPASS", app_dir))
    embedded = base / UPDATER_HELPER
    if embedded.is_file():
        try:
            import shutil
            tmp_dir = Path(tempfile.gettempdir()) / "dctools_updater"
            tmp_dir.mkdir(parents=True, exist_ok=True)
            dest = tmp_dir / f"updater_helper_{APP_VERSION}.exe"
            if not dest.is_file() or dest.stat().st_size != embedded.stat().st_size:
                shutil.copy2(str(embedded), str(dest))
            return dest
        except Exception:
            return embedded
    nearby = app_dir / UPDATER_HELPER
    if nearby.is_file():
        return nearby
    return None


def download_file(url: str, dest: Path, timeout: int = 180,
                  progress=None) -> bool:
    """Скачивает файл по URL в dest. Возвращает True при успехе.

    progress(done, total) вызывается по мере загрузки; total может быть None,
    если сервер не сообщил размер файла."""
    try:
        req = urllib.request.Request(url, headers={"User-Agent": "dctools-updater"})
        with urllib.request.urlopen(req, timeout=timeout) as resp, open(
            dest, "wb"
        ) as out:
            total = None
            try:
                total = int(resp.headers.get("Content-Length") or 0) or None
            except Exception:
                total = None
            done = 0
            while True:
                chunk = resp.read(65536)
                if not chunk:
                    break
                out.write(chunk)
                done += len(chunk)
                if progress is not None:
                    try:
                        progress(done, total)
                    except Exception:
                        pass
        return True
    except Exception:
        return False


def run_self_update(source: str, url: str = "") -> str:
    """Запускает вспомогательный процесс самообновления.

    source — URL новой версии или путь к уже скачанному файлу. url — запасной
    адрес загрузки (передаётся helper-у, если локальный файл окажется
    недоступен). Вспомогательному процессу передаётся pid текущего процесса:
    он ждёт завершения точно, а не опросом tasklist (который на рабочих ПК
    может быть недоступен). Возвращает пустую строку при успешном запуске
    helper-а, либо текст ошибки."""
    helper = helper_exe_path()
    if helper is None:
        return f"Не найден {UPDATER_HELPER} рядом с программой."
    exe = app_exe_path()
    if exe.suffix.lower() != ".exe" or exe.stem.lower() in ("python", "pythonw"):
        return ("Обновление через программу доступно только для установленной "
                "версии (DCTools.exe).")
    try:
        cmd = [str(helper), str(exe), source, str(os.getpid())]
        if url:
            cmd.append(url)
        creationflags = getattr(subprocess, "CREATE_NO_WINDOW", 0)
        subprocess.Popen(
            cmd,
            creationflags=creationflags,
            close_fds=True,
        )
        return ""
    except Exception as exc:
        return f"Не удалось запустить обновление: {exc}"