"""Вспомогательный процесс самообновления приложения.

Запускается основным приложением (updater.run_self_update) с аргументами:

    updater_helper.exe <путь_EXE> <источник> [pid] [url]

Источник — локальный уже скачанный файл или URL. pid — процесс приложения,
завершения которого нужно дождаться (точное и мгновенное ожидание вместо
опроса tasklist, который на рабочих ПК может быть недоступен). url — запасной
источник на случай, если локальный файл пропал.

Задача: дождаться выхода приложения, подменить EXE и сразу же запустить его
заново. Если подмена не удалась — вернуть приложение к жизни со старой
версией и записать причину в %TEMP%\\dctools_update_result.txt, чтобы
программа показала её пользователю, а не «исчезла» молча.
"""
from __future__ import annotations

import ctypes
import os
import shutil
import stat
import subprocess
import sys
import tempfile
import threading
import time
import urllib.request
from pathlib import Path

STILL_ACTIVE = 259


def _log(message: str) -> None:
    """Пишет строку в журнал обновления (%TEMP%\\dctools_update.log)."""
    try:
        log = Path(tempfile.gettempdir()) / "dctools_update.log"
        with open(log, "a", encoding="utf-8") as fh:
            fh.write(time.strftime("%Y-%m-%d %H:%M:%S ") + message + "\n")
    except Exception:
        pass


def _result(message: str) -> None:
    """Оставляет результат обновления для основного приложения."""
    try:
        path = Path(tempfile.gettempdir()) / "dctools_update_result.txt"
        with open(path, "w", encoding="utf-8") as fh:
            fh.write(message)
    except Exception:
        pass


def download(url: str, dest: Path) -> bool:
    try:
        req = urllib.request.Request(url, headers={"User-Agent": "dctools-updater"})
        with urllib.request.urlopen(req, timeout=180) as resp, open(dest, "wb") as out:
            while True:
                chunk = resp.read(65536)
                if not chunk:
                    break
                out.write(chunk)
        return True
    except Exception:
        return False


def _pid_alive(pid: int) -> bool:
    """True, если процесс с таким pid ещё работает."""
    try:
        kernel32 = ctypes.windll.kernel32
        handle = kernel32.OpenProcess(0x1000, False, int(pid))  # QUERY_LIMITED_INFORMATION
        if not handle:
            return False
        try:
            code = ctypes.c_ulong()
            if not kernel32.GetExitCodeProcess(handle, ctypes.byref(code)):
                return True
            return code.value == STILL_ACTIVE
        finally:
            kernel32.CloseHandle(handle)
    except Exception:
        return False


def wait_for_app_exit(exe_path: Path, pid: int | None = None,
                      timeout: float = 180.0) -> bool:
    """Ждёт завершения приложения.

    Если известен pid — проверяет именно его (быстро и без внешних программ).
    Иначе опрашивает tasklist (запасной путь). Возвращает True, если процесс
    гарантированно завершился и файл можно подменять.
    """
    if pid:
        deadline = time.time() + timeout
        while time.time() < deadline:
            if not _pid_alive(pid):
                return True
            time.sleep(0.05)
        return False

    name = exe_path.name.lower()
    deadline = time.time() + timeout
    while time.time() < deadline:
        try:
            out = subprocess.check_output(
                ["tasklist", "/FI", f"IMAGENAME eq {exe_path.name}",
                 "/NH", "/FO", "CSV"],
                creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
                text=True,
                timeout=10,
            )
            if name not in out.lower():
                return True
        except subprocess.TimeoutExpired:
            return False
        except Exception:
            pass
        time.sleep(0.25)
    return False


def replace_exe(exe: Path, new_exe: Path) -> bool:
    """Подменяет EXE: переименовывает старый в .old, ставит новый.

    Если переименование невозможно (занят антивирусом, каталог только для
    чтения), пробует перезаписать файл на месте. При любой ошибке старый
    файл возвращается на место — приложение не остаётся удалённым.
    """
    backup = exe.with_name(exe.name + ".old")
    try:
        if backup.exists():
            backup.unlink()
    except Exception:
        pass

    have_backup = False
    try:
        if exe.exists():
            os.replace(exe, backup)
            have_backup = True
        try:
            os.replace(new_exe, exe)
        except OSError:
            import shutil as _sh
            _sh.move(str(new_exe), str(exe))
        try:
            backup.unlink()
        except Exception:
            pass
        return True
    except Exception:
        if have_backup and not exe.exists():
            try:
                os.replace(backup, exe)
                have_backup = False
            except Exception:
                pass

    # запасной путь: перезапись на месте (файл мог быть только для чтения)
    try:
        try:
            os.chmod(exe, stat.S_IWRITE)
        except Exception:
            pass
        shutil.copy2(str(new_exe), str(exe))
        try:
            backup.unlink()
        except Exception:
            pass
        return True
    except Exception:
        if have_backup and not exe.exists():
            try:
                os.replace(backup, exe)
            except Exception:
                pass
        return False


def replace_exe_retry(exe: Path, new_exe: Path,
                      attempts: int = 40, delay: float = 0.25) -> bool:
    """Подменяет EXE с повторами: файл может быть ещё занят антивирусом.

    Суммарное окно ожидания — около 10 секунд: это заметно быстрее прежних
    15 секунд, но всё ещё покрывает сканирование при запуске."""
    for i in range(attempts):
        if replace_exe(exe, new_exe):
            _log(f"replace ok (attempt {i + 1})")
            return True
        time.sleep(delay)
    _log("replace failed after retries")
    return False


def launch_app(exe: Path, attempts: int = 10, delay: float = 0.3) -> bool:
    """Запускает приложение с повторами: после подмены файл может быть
    временно заблокирован антивирусом."""
    creationflags = getattr(subprocess, "CREATE_NO_WINDOW", 0)
    for i in range(attempts):
        try:
            subprocess.Popen([str(exe)], cwd=str(exe.parent),
                             creationflags=creationflags, close_fds=True)
            _log(f"launch ok (attempt {i + 1})")
            return True
        except Exception as exc:
            _log(f"launch failed: {exc}")
            time.sleep(delay)
    return False


def _fix_shortcuts(exe: Path) -> None:
    """Renames app shortcuts (Start Menu / Desktop) created under the old name.

    After an update the executable stays at the same path but the shipped
    filename/name is now 'DC Tools'. Old shortcuts pointing at 'DMTools' or
    'delfin' are removed and a fresh 'DC Tools' shortcut is created. Failures
    here are non-fatal: a failed shortcut fix must not break the update."""
    try:
        target = str(exe.resolve())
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
        if found_old or "DMTools" in exe.name:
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
    except Exception:
        pass


def _tmp_dir_for(exe: Path) -> Path:
    """Папка для нового файла: рядом с EXE (тот же том — быстрая атомарная
    подмена), иначе системная временная папка."""
    try:
        probe = exe.parent / ".dctools_write_probe"
        probe.write_bytes(b"")
        probe.unlink()
        return exe.parent
    except Exception:
        tmp = Path(tempfile.gettempdir()) / "dc_update"
        tmp.mkdir(parents=True, exist_ok=True)
        return tmp


def _fail(exe: Path, pid: int | None, message: str, code: int) -> int:
    """Фиксирует ошибку и возвращает приложение к жизни, чтобы пользователь
    не остался без программы из-за неудачного обновления."""
    _log(message)
    _result(message)
    try:
        if wait_for_app_exit(exe, pid, timeout=15.0):
            launch_app(exe)
    except Exception:
        pass
    return code


def main() -> int:
    _log("start: " + " | ".join(sys.argv[1:]))
    if len(sys.argv) < 3:
        return 1
    exe = Path(sys.argv[1])
    source = sys.argv[2]
    if exe.suffix.lower() != ".exe":
        return 1

    pid: int | None = None
    url = ""
    for extra in sys.argv[3:]:
        if pid is None and extra.isdigit():
            pid = int(extra)
        elif not url and "://" in extra:
            url = extra

    src_path = Path(source)
    try:
        local_ok = src_path.is_file() and src_path.stat().st_size > 1_000_000
    except OSError:
        local_ok = False

    new_exe = _tmp_dir_for(exe) / "dctools_new.exe"
    try:
        if new_exe.exists():
            new_exe.unlink()
    except Exception:
        pass

    if local_ok:
        try:
            shutil.copy2(str(src_path), str(new_exe))
            _log(f"copied local file {src_path}")
        except Exception as exc:
            return _fail(exe, pid, f"не удалось прочитать скачанный файл: {exc}", 2)
    else:
        link = url or source
        if not download(link, new_exe):
            return _fail(exe, pid, "не удалось скачать обновление", 2)

    # защита от «скачался HTML/обрывок»: EXE приложения заметно больше 1 МБ
    try:
        if new_exe.stat().st_size < 1_000_000:
            return _fail(exe, pid, "скачанный файл повреждён (слишком мал)", 2)
    except OSError:
        return _fail(exe, pid, "скачанный файл не найден", 2)

    if not wait_for_app_exit(exe, pid):
        _log("app did not exit in time")
        _result("приложение не закрылось — обновление отменено")
        return 4

    if not replace_exe_retry(exe, new_exe):
        return _fail(exe, pid, "не удалось заменить файл программы "
                              "(возможно, его блокирует антивирус)", 3)

    # сразу запускаем новую версию, не дожидаясь ярлыков
    launched = launch_app(exe)
    # ярлыки поправляем после запуска — они не должны задерживать перезапуск
    threading.Thread(target=_fix_shortcuts, args=(exe,), daemon=True).start()
    _result("ok" if launched else "обновление установлено, но запуск не удался")
    _log("update finished")
    return 0


if __name__ == "__main__":
    sys.exit(main())
