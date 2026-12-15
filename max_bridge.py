"""Приём заданий из MAX: разбор обновлений бота и очередь в файле.

Чистая логика без сети и Tk: из ответа `/updates` выбираются сообщения
владельца бота (user_id из feedback_user_id.txt), формируется запись для
`inbox/max-tasks.md`. Поллер — `tools/max_poller.py`, ответ в MAX —
`tools/max_reply.py`.
"""

from __future__ import annotations

import datetime as _dt
import json
from pathlib import Path


def _extract_attachments(message: dict) -> list[dict]:
    """Вложения сообщения MAX (image/file/video/audio) с прямыми ссылками."""
    body = message.get("body") or {}
    raw = body.get("attachments") or message.get("attachments") or []
    items: list[dict] = []
    for attachment in raw:
        if not isinstance(attachment, dict):
            continue
        payload = attachment.get("payload") or {}
        if not isinstance(payload, dict):
            continue
        url = payload.get("url") or attachment.get("url") or ""
        if not isinstance(url, str) or not url:
            continue
        items.append({
            "type": str(attachment.get("type") or ""),
            "url": url,
            "filename": str(payload.get("filename") or ""),
            "size": payload.get("size"),
        })
    return items


def extract_tasks(payload: dict, owner_id: str) -> list[dict]:
    """Возвращает сообщения владельца из ответа `/updates`.

    Каждое задание: {"id": str, "text": str, "timestamp": int|None,
    "attachments": list[dict]}. Сообщения других пользователей и пустые
    сообщения без вложений пропускаются.
    """
    owner = str(owner_id or "").strip()
    if not owner or not isinstance(payload, dict):
        return []
    tasks: list[dict] = []
    for update in payload.get("updates") or []:
        if not isinstance(update, dict):
            continue
        kind = str(update.get("update_type") or "")
        message = update.get("message")
        if not isinstance(message, dict):
            continue
        if kind and kind != "message_created":
            continue
        sender = message.get("sender") or {}
        if str(sender.get("user_id") or "") != owner:
            continue
        body = message.get("body") or {}
        text = str(body.get("text") or message.get("text") or "").strip()
        attachments = _extract_attachments(message)
        if not text and not attachments:
            continue
        mid = body.get("mid") or message.get("id") or ""
        timestamp = update.get("timestamp") or message.get("timestamp")
        tasks.append({
            "id": str(mid),
            "text": text,
            "timestamp": int(timestamp) if isinstance(timestamp, (int, float)) else None,
            "attachments": attachments,
        })
    return tasks


def format_task(task: dict, received: _dt.datetime | None = None) -> str:
    """Форматирует задание как секцию markdown для inbox-файла."""
    received = received or _dt.datetime.now()
    stamp = received.strftime("%Y-%m-%d %H:%M:%S")
    mid = str(task.get("id") or "?")
    text = str(task.get("text") or "").strip() or "(без текста)"
    lines = [f"## [{stamp}] MAX #{mid}", "", text]
    attachments = task.get("attachments") or []
    if attachments:
        lines += ["", "Вложения:"]
        for item in attachments:
            label = item.get("path") or item.get("url") or ""
            kind = item.get("type") or "файл"
            lines.append(f"- {label} ({kind})")
    lines += ["", "Статус: новое", ""]
    return "\n".join(lines) + "\n"


def append_tasks(path: Path, tasks: list[dict],
                 received: _dt.datetime | None = None) -> int:
    """Дописывает задания в inbox-файл. Возвращает число добавленных."""
    if not tasks:
        return 0
    path.parent.mkdir(parents=True, exist_ok=True)
    header = "" if path.exists() else (
        "# Задания из MAX\n\n"
        "Задания, присланные боту MAX. После выполнения ответ уходит в MAX "
        "через `python tools/max_reply.py`.\n\n"
    )
    blocks = "".join(format_task(task, received) + "\n" for task in tasks)
    with open(path, "a", encoding="utf-8") as fh:
        fh.write(header + blocks)
    return len(tasks)


def load_state(path: Path) -> dict:
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
        return data if isinstance(data, dict) else {}
    except Exception:
        return {}


def save_state(path: Path, state: dict) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(state, ensure_ascii=False), encoding="utf-8")


def detect_extension(data: bytes, content_type: str = "", url: str = "") -> str:
    """Расширение файла по сигнатуре; запасной путь — Content-Type и URL.

    MAX отдаёт вложения (например, скриншоты WebP) без Content-Type, поэтому
    сначала смотрим магические байты."""
    head = data[:16] if data else b""
    if head.startswith(b"\x89PNG\r\n\x1a\n"):
        return ".png"
    if head.startswith(b"\xff\xd8"):
        return ".jpg"
    if head.startswith(b"RIFF") and head[8:12] == b"WEBP":
        return ".webp"
    if head.startswith((b"GIF87a", b"GIF89a")):
        return ".gif"
    if head.startswith(b"BM"):
        return ".bmp"
    if head.startswith(b"%PDF"):
        return ".pdf"
    ctype = (content_type or "").lower()
    by_type = {
        "image/png": ".png",
        "image/jpeg": ".jpg",
        "image/webp": ".webp",
        "image/gif": ".gif",
        "image/bmp": ".bmp",
        "application/pdf": ".pdf",
        "text/plain": ".txt",
    }
    for prefix, ext in by_type.items():
        if ctype.startswith(prefix):
            return ext
    path = (url or "").split("?")[0]
    suffix = Path(path).suffix.lower()
    if suffix == ".jpe":
        return ".jpg"
    if 2 <= len(suffix) <= 6 and suffix[1:].isalnum():
        return suffix
    return ".bin"


def split_message(text: str, limit: int = 4000) -> list[str]:
    """Режет длинный ответ на части не длиннее limit символов."""
    text = (text or "").strip()
    if not text:
        return []
    parts: list[str] = []
    while len(text) > limit:
        cut = text.rfind("\n", 0, limit)
        if cut <= 0:
            cut = limit
        parts.append(text[:cut].strip())
        text = text[cut:].strip()
    if text:
        parts.append(text)
    return parts


# Меню команд бота в MAX (PATCH /me/commands).
BOT_COMMANDS: list[dict] = [
    {"name": "task", "description": "Отправить задание ассистенту"},
    {"name": "status", "description": "Статус очереди заданий"},
    {"name": "help", "description": "Как это работает"},
]

HELP_TEXT = (
    "Этот бот передаёт задания ассистенту MultiTool.\n\n"
    "Просто напишите задание обычным сообщением — оно попадёт в очередь, "
    "а ответ придёт сюда, когда задание будет выполнено.\n\n"
    "Команды:\n"
    "/task — как отправить задание\n"
    "/status — сколько заданий ждёт выполнения\n"
    "/help — эта справка"
)


def parse_command(text: str) -> str:
    """Имя команды из сообщения: 'task' из '/task' или '/task@bot'. Пусто — не команда."""
    t = (text or "").strip()
    if not t.startswith("/"):
        return ""
    head = t[1:].split(None, 1)[0] if len(t) > 1 else ""
    return head.split("@", 1)[0].lower()


def command_reply(command: str, pending: int) -> str:
    """Текст ответа бота на команду меню."""
    if command == "task":
        return ("Напишите задание одним сообщением — оно попадёт в очередь "
                "к ассистенту MultiTool. Ответ придёт сюда.")
    if command == "status":
        if pending > 0:
            return f"В очереди новых заданий: {pending}."
        return "Новых заданий в очереди нет."
    if command in ("start", "help"):
        return HELP_TEXT
    return ("Неизвестная команда. Напишите задание текстом или используйте "
            "меню команд: /task, /status, /help.")


def pending_count(inbox_path: Path) -> int:
    """Сколько заданий в inbox-файле ещё со статусом «новое»."""
    try:
        text = inbox_path.read_text(encoding="utf-8")
    except OSError:
        return 0
    return text.count("Статус: новое")


def extract_started(payload: dict, owner_id: str) -> bool:
    """True, если владелец запустил бота (событие bot_started)."""
    owner = str(owner_id or "").strip()
    if not owner or not isinstance(payload, dict):
        return False
    for update in payload.get("updates") or []:
        if not isinstance(update, dict):
            continue
        if str(update.get("update_type") or "") != "bot_started":
            continue
        user = update.get("user") or {}
        if str(user.get("user_id") or "") == owner:
            return True
    return False
