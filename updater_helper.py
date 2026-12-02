"""Р’СЃРїРѕРјРѕРіР°С‚РµР»СЊРЅС‹Р№ РїСЂРѕС†РµСЃСЃ СЃР°РјРѕРѕР±РЅРѕРІР»РµРЅРёСЏ РїСЂРёР»РѕР¶РµРЅРёСЏ.

Р—Р°РїСѓСЃРєР°РµС‚СЃСЏ РѕСЃРЅРѕРІРЅС‹Рј РїСЂРёР»РѕР¶РµРЅРёРµРј (updater.run_self_update) СЃРѕ СЃР»РµРґСѓСЋС‰РёРјРё
Р°СЂРіСѓРјРµРЅС‚Р°РјРё:
    updater_helper.exe <РїСѓС‚СЊ_Рє_С‚РµРєСѓС‰РµРјСѓ_EXE> <URL_РЅРѕРІРѕРіРѕ_EXE>

Р—Р°РґР°С‡Р°: СЃРєР°С‡Р°С‚СЊ РЅРѕРІС‹Р№ EXE РІРѕ РІСЂРµРјРµРЅРЅСѓСЋ РїР°РїРєСѓ, РґРѕР¶РґР°С‚СЊСЃСЏ, РїРѕРєР° РѕСЃРЅРѕРІРЅРѕР№
РїСЂРѕС†РµСЃСЃ Р·Р°РІРµСЂС€РёС‚СЃСЏ, РїРѕРґРјРµРЅРёС‚СЊ С„Р°Р№Р» РїСЂРёР»РѕР¶РµРЅРёСЏ Рё РїРµСЂРµР·Р°РїСѓСЃС‚РёС‚СЊ РµРіРѕ.

Р­С‚Рѕ РѕС‚РґРµР»СЊРЅС‹Р№ РёСЃРїРѕР»РЅСЏРµРјС‹Р№ С„Р°Р№Р», РїРѕСЌС‚РѕРјСѓ РјРѕР¶РµС‚ РїРµСЂРµР·Р°РїРёСЃР°С‚СЊ EXE, РїРѕРєР°
РѕСЃРЅРѕРІРЅРѕРµ РїСЂРёР»РѕР¶РµРЅРёРµ Р·Р°РїСѓС‰РµРЅРѕ.
"""
from __future__ import annotations

import os
import subprocess
import sys
import tempfile
import time
import urllib.request
from pathlib import Path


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


def wait_for_app_exit(exe_path: Path, timeout: float = 120.0) -> bool:
    """Ждёт, пока процесс приложения завершится.

    Возвращает True, если процесс гарантированно не запущен и файл можно
    подменять. При неопределённости (tasklist завис) — False, чтобы не
    перезаписывать работающий EXE.
    """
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
            # /NH — без заголовка; если процесса нет, tasklist пишет INFO-строку,
            # в которой имени файла нет.
            if name not in out.lower():
                return True
        except subprocess.TimeoutExpired:
            return False
        except Exception:
            pass
        time.sleep(1.0)
    return False


def replace_exe(exe: Path, new_exe: Path) -> bool:
    """Подменяет EXE атомарно: старый файл переименовывается в .old,
    затем на его место ставится новый. При любой ошибке старый файл
    возвращается на место — приложение не остаётся удалённым."""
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
            # разные тома — переносим копированием
            import shutil
            shutil.move(str(new_exe), str(exe))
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




def _fix_shortcuts(exe: Path) -> None:
    """Renames app shortcuts (Start Menu / Desktop) created under the old name.

    After an update the executable stays at the same path but the shipped
    filename/name is now 'DC Tools'. Old shortcuts pointing at 'DMTools' or
    'delfin' are removed and a fresh 'DC Tools' shortcut is created. Failures
    here are non-fatal: a failed shortcut fix must not break the update."""
    try:
        import os
        import subprocess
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
    """Папка для скачивания: рядом с EXE (тот же том — быстрая атомарная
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


def _log(message: str) -> None:
    """Пишет строку в журнал обновления (%TEMP%\\dctools_update.log)."""
    try:
        log = Path(tempfile.gettempdir()) / "dctools_update.log"
        with open(log, "a", encoding="utf-8") as fh:
            fh.write(time.strftime("%Y-%m-%d %H:%M:%S ") + message + "\n")
    except Exception:
        pass


def replace_exe_retry(exe: Path, new_exe: Path,
                      attempts: int = 15, delay: float = 1.0) -> bool:
    """Подменяет EXE с повторами: файл может быть ещё занят антивирусом."""
    for i in range(attempts):
        if replace_exe(exe, new_exe):
            _log(f"replace ok (attempt {i + 1})")
            return True
        time.sleep(delay)
    _log("replace failed after retries")
    return False


def launch_app(exe: Path, attempts: int = 8, delay: float = 1.5) -> bool:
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


def main() -> int:
    if len(sys.argv) < 3:
        return 1
    exe = Path(sys.argv[1])
    source = sys.argv[2]
    if exe.suffix.lower() != ".exe":
        return 1

    new_exe = _tmp_dir_for(exe) / "dctools_new.exe"
    try:
        if new_exe.exists():
            new_exe.unlink()
    except Exception:
        pass

    # источник — либо локальный уже скачанный файл, либо URL
    src_path = Path(source)
    if src_path.is_file():
        try:
            import shutil
            shutil.copy2(str(src_path), str(new_exe))
            _log(f"copied local file {src_path}")
        except Exception as exc:
            _log(f"copy failed: {exc}")
            return 2
    else:
        if not download(source, new_exe):
            _log(f"download failed: {source}")
            return 2
    # защита от «скачался HTML/обрывок»: EXE приложения заметно больше 1 МБ
    try:
        if new_exe.stat().st_size < 1_000_000:
            _log("downloaded file too small")
            return 2
    except OSError:
        return 2

    if not wait_for_app_exit(exe):
        _log("app did not exit in time")
        return 4

    if not replace_exe_retry(exe, new_exe):
        return 3

    _fix_shortcuts(exe)

    # перезапускаем приложение (с повторами)
    launch_app(exe)
    _log("update finished")
    return 0


if __name__ == "__main__":
    sys.exit(main())
