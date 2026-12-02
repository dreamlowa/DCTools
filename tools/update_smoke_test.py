"""Смоук-тест механизма обновления: helper должен заменить EXE и запустить его.

Запуск: python tools/update_smoke_test.py
Требует собранный dist\\updater_helper.exe. Проверяет, что после выхода
«приложения» файл подменён новым, а helper записал успешный результат.

Тест ничего не меняет в рабочей папке проекта: всё делается во временном
каталоге, а роль приложения играет копия cmd.exe.
"""
from __future__ import annotations

import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
HELPER = ROOT / "dist" / "updater_helper.exe"
CREATE_NO_WINDOW = 0x08000000


def _fail(message: str) -> int:
    print(f"FAIL: {message}")
    return 1


def main() -> int:
    if not HELPER.is_file():
        return _fail(f"нет {HELPER} — сначала соберите helper (build_exe.ps1)")

    tmp = Path(tempfile.mkdtemp(prefix="updtest_"))
    app = tmp / "app.exe"
    source = tmp / "new_app.exe"
    log = Path(tempfile.gettempdir()) / "dctools_update.log"
    result = Path(tempfile.gettempdir()) / "dctools_update_result.txt"

    try:
        # старое «приложение» — живой процесс, который мы потом закроем
        shutil.copy2(r"C:\Windows\System32\cmd.exe", app)
        before = log.read_text(encoding="utf-8", errors="replace") if log.is_file() else ""
        try:
            result.unlink()
        except OSError:
            pass

        proc = subprocess.Popen(
            [str(app), "/c", "timeout", "/t", "30"],
            creationflags=CREATE_NO_WINDOW,
        )

        # новый файл — helper (>1 МБ), чтобы прошла проверка размера
        shutil.copy2(HELPER, source)
        new_size = source.stat().st_size

        helper = subprocess.Popen(
            [str(HELPER), str(app), str(source), str(proc.pid)],
            creationflags=CREATE_NO_WINDOW,
        )
        time.sleep(0.7)
        proc.kill()
        proc.wait(timeout=10)
        code = helper.wait(timeout=60)

        problems: list[str] = []
        if code != 0:
            problems.append(f"helper вернул код {code}")
        if not app.is_file():
            problems.append("файл приложения исчез")
        elif app.stat().st_size != new_size:
            problems.append(
                f"EXE не заменён (размер {app.stat().st_size}, ожидался {new_size})")
        after = log.read_text(encoding="utf-8", errors="replace") if log.is_file() else ""
        fresh = after[len(before):]
        for needle in ("replace ok", "launch ok", "update finished"):
            if needle not in fresh:
                problems.append(f"в логе нет «{needle}»")
        if not result.is_file():
            problems.append("нет файла результата")
        elif result.read_text(encoding="utf-8").strip() != "ok":
            problems.append(
                f"результат: {result.read_text(encoding='utf-8').strip()!r}")

        if problems:
            print("--- новый лог ---")
            print(fresh.strip())
            return _fail("; ".join(problems))

        print("PASS: обновление заменило EXE и запустило его")
        return 0
    finally:
        for p in (app, source):
            try:
                p.unlink()
            except OSError:
                pass
        try:
            tmp.rmdir()
        except OSError:
            pass
        try:
            result.unlink()
        except OSError:
            pass


if __name__ == "__main__":
    sys.exit(main())
