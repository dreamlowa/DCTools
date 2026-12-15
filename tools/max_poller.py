"""Приёмник заданий из MAX: long polling бота и очередь в inbox/max-tasks.md.

Запуск вручную:
    .\\.venv-build\\Scripts\\python.exe tools\\max_poller.py

Для автозапуска на ПК пользователя можно поставить задачу в Планировщике
Windows (при входе в систему) с той же командой. Токен бота и user_id
владельца берутся из feedback_token.txt и feedback_user_id.txt (в git не
попадают) либо из переменных DCTOOLS_FEEDBACK_TOKEN /
DCTOOLS_FEEDBACK_USER_ID.

Что делает: опрашивает `GET /updates`, отбирает сообщения владельца,
дописывает их в `inbox/max-tasks.md`, отвечает в MAX «задание принято»
и сохраняет marker, чтобы не дублировать задания после перезапуска.
Само выполнение заданий остаётся за ассистентом в чате MultiTool: при
открытии чата он читает inbox и отвечает через tools/max_reply.py.
"""

from __future__ import annotations

import argparse
import sys
import time
import urllib.parse
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT))
sys.path.insert(0, str(ROOT / "tools"))

import max_bridge  # noqa: E402
try:
    import max_deliver  # noqa: E402
except Exception:  # noqa: BLE001 - на не-Windows доставка просто недоступна
    max_deliver = None  # type: ignore[assignment]
from feedback import (  # noqa: E402
    MAX_API,
    FeedbackError,
    _api_request,
    embedded_token,
    embedded_user_id,
    send_message,
)


def _state_path() -> Path:
    import os
    import tempfile

    base = Path(os.environ.get("APPDATA", tempfile.gettempdir())) / "DCTools"
    return base / "max_poller_state.json"


INBOX = ROOT / "inbox" / "max-tasks.md"
FILES_DIR = INBOX.parent / "files"


def download_attachments(token: str, task: dict) -> None:
    """Скачивает вложения задания в inbox/files и дописывает пути в task."""
    import mimetypes
    import urllib.error
    import urllib.request

    attachments = task.get("attachments") or []
    if not attachments:
        return
    mid = str(task.get("id") or "msg")
    safe_mid = "".join(ch if ch.isalnum() else "_" for ch in mid)[-24:]
    stamp = time.strftime("%Y%m%d-%H%M%S")
    for index, item in enumerate(attachments, start=1):
        url = str(item.get("url") or "")
        if not url:
            continue
        try:
            request = urllib.request.Request(
                url,
                headers={"Authorization": token,
                         "User-Agent": "dctools-max-poller"},
            )
            try:
                response = urllib.request.urlopen(request, timeout=60)
            except urllib.error.HTTPError as exc:
                if exc.code not in (401, 403):
                    raise
                response = urllib.request.urlopen(
                    urllib.request.Request(
                        url, headers={"User-Agent": "dctools-max-poller"}),
                    timeout=60)
            with response:
                data = response.read()
                ctype = (response.headers.get("Content-Type") or "").split(";")[0].strip()
            ext = mimetypes.guess_extension(ctype) or ""
            if not ext:
                ext = Path(url.split("?")[0]).suffix or ".bin"
            if ext == ".jpe":
                ext = ".jpg"
            FILES_DIR.mkdir(parents=True, exist_ok=True)
            path = FILES_DIR / f"{stamp}_{safe_mid}_{index}{ext}"
            path.write_bytes(data)
            item["path"] = str(path)
            item["content_type"] = ctype
            log(f"вложение сохранено: {path} ({len(data)} байт)")
        except Exception as exc:  # noqa: BLE001
            log(f"не удалось скачать вложение {url}: {exc}")


def delivery_text(task: dict) -> str:
    """Текст задания для вставки в чат MultiTool (с путями вложений)."""
    text = str(task.get("text") or "").strip()
    paths = [str(item.get("path")) for item in (task.get("attachments") or [])
             if item.get("path")]
    lines = [f"[MAX] {text}".strip()]
    if paths:
        lines.append("Вложения: " + ", ".join(paths))
    return "\n".join(lines)


def log(message: str) -> None:
    import os
    import tempfile

    base = Path(os.environ.get("APPDATA", tempfile.gettempdir())) / "DCTools"
    try:
        base.mkdir(parents=True, exist_ok=True)
        path = base / "max_poller.log"
        if path.exists() and path.stat().st_size > 512_000:
            path.unlink()
        with open(path, "a", encoding="utf-8") as fh:
            fh.write(time.strftime("%Y-%m-%d %H:%M:%S ") + message + "\n")
    except Exception:
        pass


def poll_once(token: str, owner: str, state_path: Path, ack: bool) -> int:
    """Один запрос /updates. Возвращает число принятых заданий."""
    state = max_bridge.load_state(state_path)
    marker = str(state.get("marker") or "")
    params: dict[str, object] = {"timeout": 30, "limit": 100}
    if marker:
        params["marker"] = marker
    query = urllib.parse.urlencode(params)
    payload = _api_request(
        f"{MAX_API}/updates?{query}", token=token, method="GET")
    new_marker = str(payload.get("marker") or marker)

    if max_bridge.extract_started(payload, owner):
        try:
            send_message(token, owner, max_bridge.HELP_TEXT)
        except FeedbackError as exc:
            log(f"не удалось отправить приветствие: {exc}")

    tasks = max_bridge.extract_tasks(payload, owner)
    queued: list[dict] = []
    for task in tasks:
        command = max_bridge.parse_command(task["text"])
        if command:
            reply = max_bridge.command_reply(
                command, max_bridge.pending_count(INBOX))
            try:
                send_message(token, owner, reply)
            except FeedbackError as exc:
                log(f"не удалось ответить на /{command}: {exc}")
        else:
            queued.append(task)

    if queued:
        for task in queued:
            download_attachments(token, task)
        max_bridge.append_tasks(INBOX, queued)
        log(f"принято заданий: {len(queued)}")
        if ack:
            for task in queued:
                short = task["text"].replace("\n", " ")[:120]
                try:
                    send_message(
                        token, owner,
                        f"✅ Задание принято (#{task['id']}): {short}")
                except FeedbackError as exc:
                    log(f"не удалось ответить: {exc}")
        if max_deliver is not None:
            for task in queued:
                try:
                    delivered = bool(max_deliver.deliver(delivery_text(task)))
                except Exception as exc:  # noqa: BLE001
                    delivered = False
                    log(f"ошибка доставки в MultiTool: {exc}")
                log(
                    "доставлено в MultiTool" if delivered
                    else "окно MultiTool не найдено — задание ждёт в inbox"
                )
    if new_marker and new_marker != marker:
        state["marker"] = new_marker
        max_bridge.save_state(state_path, state)
    return len(queued)


def main() -> int:
    parser = argparse.ArgumentParser(description="Приём заданий из MAX")
    parser.add_argument("--once", action="store_true",
                        help="один запрос /updates и выход")
    parser.add_argument("--no-ack", action="store_true",
                        help="не отвечать в MAX «задание принято»")
    args = parser.parse_args()

    token = embedded_token()
    owner = embedded_user_id()
    if not token:
        print("Нет токена бота: нужен feedback_token.txt или "
              "DCTOOLS_FEEDBACK_TOKEN.", file=sys.stderr)
        return 2
    if not owner:
        print("Нет user_id владельца: нужен feedback_user_id.txt или "
              "DCTOOLS_FEEDBACK_USER_ID.", file=sys.stderr)
        return 2

    state_path = _state_path()
    log("поллер запущен")
    print(f"Слушаю MAX для user_id {owner}. Задания: {INBOX}")
    while True:
        try:
            count = poll_once(token, owner, state_path, ack=not args.no_ack)
            if args.once:
                print(f"Принято заданий: {count}")
                return 0
        except FeedbackError as exc:
            log(f"ошибка опроса: {exc}")
            print(f"Ошибка: {exc}", file=sys.stderr)
            if args.once:
                return 1
            time.sleep(5)
        except KeyboardInterrupt:
            return 0
        except Exception as exc:  # noqa: BLE001 - фоновый поллер не должен падать
            log(f"неожиданная ошибка: {exc}")
            if args.once:
                raise
            time.sleep(5)


if __name__ == "__main__":
    sys.exit(main())
