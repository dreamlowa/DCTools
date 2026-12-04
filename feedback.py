"""Отправка сообщений об ошибке в мессенджер MAX через Bot API.

Документация: https://dev.max.ru/docs-api

Схема: приложение собирает текст, по кнопке отправляет его боту, а бот —
получателю (user_id). Вложения загружаются двухшагово: /uploads выдаёт URL,
файл уходит на этот URL, затем токен вложения передаётся в /messages.
Ограничения MAX: изображения — до 50 МБ, документы — до 4 ГБ, не больше
12 вложений, тип «file» — по одному на сообщение, текст — до 4000 символов.
"""
from __future__ import annotations

import json
import mimetypes
import os
import sys
import time
import urllib.error
import urllib.parse
import urllib.request
import uuid
from pathlib import Path

MAX_API = "https://platform-api2.max.ru"

IMAGE_SUFFIXES = {".jpg", ".jpeg", ".png", ".gif", ".tif", ".tiff", ".bmp", ".heic"}
IMAGE_LIMIT_BYTES = 50 * 1024 * 1024
FILE_LIMIT_BYTES = 4 * 1024 * 1024 * 1024
MAX_ATTACHMENTS = 12
TEXT_LIMIT = 4000
MESSAGE_RATE_DELAY = 0.6


class FeedbackError(RuntimeError):
    """Ошибка отправки сообщения в MAX."""


def attachment_kind(path: Path) -> str:
    """Тип вложения для MAX: картинка или документ."""
    return "image" if path.suffix.lower() in IMAGE_SUFFIXES else "file"


def validate_attachments(paths: list[Path]) -> list[str]:
    """Проверяет вложения по правилам MAX. Возвращает список проблем."""
    problems: list[str] = []
    if len(paths) > MAX_ATTACHMENTS:
        problems.append(
            f"Слишком много вложений: {len(paths)} (MAX принимает не больше {MAX_ATTACHMENTS})."
        )
    for path in paths:
        if not path.is_file():
            problems.append(f"Файл не найден: {path}")
            continue
        size = path.stat().st_size
        kind = attachment_kind(path)
        limit = IMAGE_LIMIT_BYTES if kind == "image" else FILE_LIMIT_BYTES
        if size > limit:
            limit_mb = limit // (1024 * 1024)
            problems.append(
                f"{path.name}: {size / 1024 / 1024:.1f} МБ — больше лимита MAX ({limit_mb} МБ)."
            )
        if len(path.name) > 200:
            problems.append(f"{path.name}: имя длиннее 200 символов.")
    return problems


def build_report(topic: str, description: str, contact: str, app_version: str) -> str:
    """Текст сообщения: тема, версия программы, описание и контакт."""
    lines = [f"Тема: {topic}", f"Версия программы: {app_version}"]
    if contact.strip():
        lines.append(f"Контакт: {contact.strip()}")
    lines += ["", description.strip()]
    text = "\n".join(lines).strip()
    return text[:TEXT_LIMIT]


def check_token(token: str) -> str:
    """Проверяет токен бота MAX (GET /me). Возвращает имя бота."""
    token = (token or "").strip()
    if not token:
        raise FeedbackError("Не задан токен бота MAX.")
    data = _api_request(f"{MAX_API}/me", token=token, method="GET")
    name = data.get("name") or data.get("username") or "бот MAX"
    return str(name)


def user_id_from_update(update: dict) -> str:
    """Достаёт user_id отправителя из обновления MAX (bot_started/message_created)."""
    if not isinstance(update, dict):
        return ""
    user = update.get("user") or {}
    if isinstance(user, dict) and user.get("user_id"):
        return str(user["user_id"])
    message = update.get("message") or {}
    sender = message.get("sender") or {}
    if isinstance(sender, dict) and sender.get("user_id"):
        return str(sender["user_id"])
    return ""


def wait_for_user_id(token: str, timeout: float = 120.0, progress=None) -> str:
    """Ждёт сообщение боту (например, /start) и возвращает user_id отправителя.

    Позволяет получить ID прямо из формы, без запуска отдельного скрипта:
    пользователь вставляет токен, нажимает «Получить ID» и отправляет боту
    /start. Время ожидания ограничено timeout секундами.
    """
    token = (token or "").strip()
    if not token:
        raise FeedbackError("Не задан токен бота MAX.")
    deadline = time.time() + timeout
    marker = ""
    while time.time() < deadline:
        params: dict[str, object] = {"timeout": 30, "limit": 100}
        if marker:
            params["marker"] = marker
        query = urllib.parse.urlencode(params)
        payload = _api_request(
            f"{MAX_API}/updates?{query}", token=token, method="GET")
        marker = str(payload.get("marker") or marker)
        for update in payload.get("updates") or []:
            user_id = user_id_from_update(update)
            if user_id:
                return user_id
        if progress:
            progress("Жду /start от вас в MAX…")
    raise FeedbackError(
        "Не дождался сообщения от вас. Отправьте боту /start и повторите.")


def _api_request(url: str, *, token: str, data: bytes | None = None,
                 headers: dict | None = None, method: str = "POST") -> dict:
    request_headers = {"Authorization": token}
    if headers:
        request_headers.update(headers)
    request = urllib.request.Request(url, data=data, headers=request_headers, method=method)
    try:
        with urllib.request.urlopen(request, timeout=60) as response:
            body = response.read().decode("utf-8", errors="replace")
    except urllib.error.HTTPError as exc:
        detail = exc.read().decode("utf-8", errors="replace")[:300]
        raise FeedbackError(f"MAX ответил {exc.code}: {detail}") from exc
    except urllib.error.URLError as exc:
        raise FeedbackError(f"Нет связи с MAX: {exc.reason}") from exc
    try:
        return json.loads(body) if body else {}
    except json.JSONDecodeError as exc:
        raise FeedbackError(f"Неожиданный ответ MAX: {body[:200]}") from exc


def _find_token(payload: object) -> str:
    """Ищет токен вложения в ответе загрузки (структура различается для
    изображений и документов)."""
    if isinstance(payload, dict):
        value = payload.get("token")
        if isinstance(value, str) and value:
            return value
        for value in payload.values():
            found = _find_token(value)
            if found:
                return found
    elif isinstance(payload, list):
        for item in payload:
            found = _find_token(item)
            if found:
                return found
    return ""


def _multipart_body(path: Path) -> tuple[str, bytes]:
    boundary = "----DCTools" + uuid.uuid4().hex
    mime = mimetypes.guess_type(path.name)[0] or "application/octet-stream"
    content = path.read_bytes()
    body = b"".join([
        f"--{boundary}\r\n".encode("utf-8"),
        f'Content-Disposition: form-data; name="data"; filename="{path.name}"\r\n'.encode("utf-8"),
        f"Content-Type: {mime}\r\n\r\n".encode("utf-8"),
        content,
        b"\r\n",
        f"--{boundary}--\r\n".encode("utf-8"),
    ])
    return boundary, body


def upload_attachment(token: str, path: Path) -> tuple[str, str]:
    """Загружает файл в MAX. Возвращает (тип, токен вложения)."""
    kind = attachment_kind(path)
    upload = _api_request(f"{MAX_API}/uploads?type={kind}", token=token)
    url = upload.get("url")
    if not isinstance(url, str) or not url:
        raise FeedbackError(f"MAX не выдал адрес загрузки: {upload}")
    boundary, body = _multipart_body(path)
    uploaded = _api_request(
        url,
        token=token,
        data=body,
        headers={"Content-Type": f"multipart/form-data; boundary={boundary}"},
    )
    attachment_token = _find_token(uploaded)
    if not attachment_token:
        raise FeedbackError(f"MAX не вернул токен вложения: {uploaded}")
    return kind, attachment_token


def send_message(token: str, user_id: str, text: str,
                 attachments: list[dict] | None = None) -> None:
    """Отправляет одно сообщение пользователю MAX."""
    payload: dict = {"text": text[:TEXT_LIMIT]}
    if attachments:
        payload["attachments"] = attachments
    body = json.dumps(payload, ensure_ascii=False).encode("utf-8")
    _api_request(
        f"{MAX_API}/messages?user_id={urllib.parse.quote(str(user_id))}",
        token=token,
        data=body,
        headers={"Content-Type": "application/json"},
    )


def send_feedback(
    token: str,
    user_id: str,
    text: str,
    paths: list[Path],
    progress=None,
) -> int:
    """Отправляет отчёт и вложения. Возвращает число отправленных сообщений.

    Картинки уходят вместе с текстом (до 12), документы — отдельными
    сообщениями: MAX разрешает только один «file» на сообщение.
    """
    token = (token or "").strip()
    user_id = (user_id or "").strip()
    if not token:
        raise FeedbackError("Не задан токен бота MAX.")
    if not user_id:
        raise FeedbackError("Не задан ID получателя в MAX.")

    problems = validate_attachments(paths)
    if problems:
        raise FeedbackError("\n".join(problems))

    images = [p for p in paths if attachment_kind(p) == "image"]
    documents = [p for p in paths if attachment_kind(p) != "image"]

    sent = 0
    image_attachments: list[dict] = []
    for index, path in enumerate(images, 1):
        if progress:
            progress(f"Загрузка изображения {index} из {len(images)}: {path.name}")
        kind, attachment_token = upload_attachment(token, path)
        image_attachments.append({"type": kind, "payload": {"token": attachment_token}})

    if progress:
        progress("Отправка сообщения…")
    send_message(token, user_id, text, image_attachments or None)
    sent += 1

    for index, path in enumerate(documents, 1):
        if progress:
            progress(f"Загрузка документа {index} из {len(documents)}: {path.name}")
        kind, attachment_token = upload_attachment(token, path)
        time.sleep(MESSAGE_RATE_DELAY)
        send_message(
            token,
            user_id,
            f"Вложение к сообщению об ошибке: {path.name}",
            [{"type": kind, "payload": {"token": attachment_token}}],
        )
        sent += 1

    return sent

def send_via_server(server_url: str, api_key: str, report: str,
                    paths: list[Path], timeout: float = 90.0) -> int:
    """Отправляет отчёт на собственный сервер отчётности.

    Сервер держит токен бота MAX у себя и пересылает сообщение администратору,
    поэтому в приложении токен не нужен. Возвращает число вложений.
    """
    if not server_url:
        raise FeedbackError("Не задан адрес сервера отчётности.")
    boundary = "----DCTools" + uuid.uuid4().hex
    parts: list[bytes] = []

    def field(name: str, value: str) -> None:
        parts.append(
            (f"--{boundary}\r\n"
             f'Content-Disposition: form-data; name="{name}"\r\n\r\n'
             f"{value}\r\n").encode("utf-8"))

    field("text", report)
    field("app", "DC Tools")
    for index, path in enumerate(paths, start=1):
        mime = mimetypes.guess_type(path.name)[0] or "application/octet-stream"
        parts.append(
            (f"--{boundary}\r\n"
             f'Content-Disposition: form-data; name="file{index}"; '
             f'filename="{path.name}"\r\n'
             f"Content-Type: {mime}\r\n\r\n").encode("utf-8")
            + path.read_bytes() + b"\r\n")
    parts.append(f"--{boundary}--\r\n".encode("utf-8"))

    request = urllib.request.Request(
        server_url, data=b"".join(parts), method="POST",
        headers={"Content-Type": f"multipart/form-data; boundary={boundary}",
                 "User-Agent": "DCTools-feedback/1"},
    )
    if api_key:
        request.add_header("X-Feedback-Key", api_key)
    try:
        with urllib.request.urlopen(request, timeout=timeout) as response:
            payload = response.read().decode("utf-8", "replace")
    except urllib.error.HTTPError as exc:
        detail = exc.read().decode("utf-8", "replace")[:300]
        raise FeedbackError(f"Сервер отчётов ответил {exc.code}: {detail}") from exc
    except Exception as exc:
        raise FeedbackError(f"Нет связи с сервером отчётов: {exc}") from exc
    try:
        result = json.loads(payload)
    except Exception:
        result = {}
    if result.get("status") not in (None, "ok"):
        raise FeedbackError(str(result.get("message") or "Сервер отчётов вернул ошибку."))
    return len(paths)

def make_report_zip(target: Path, text: str, attachments: list[Path]) -> Path:
    """Сохраняет отчёт и вложения в ZIP — можно отправить любым способом."""
    import zipfile

    with zipfile.ZipFile(target, "w", zipfile.ZIP_DEFLATED) as archive:
        archive.writestr("report.txt", text)
        for path in attachments:
            try:
                archive.write(path, arcname=Path(path).name)
            except Exception:
                continue
    return target


def build_eml(text: str, subject: str, recipient: str,
              attachments: list[Path]) -> bytes:
    """Готовое письмо (.eml) с текстом и вложениями — без токенов и серверов.

    Файл открывается в почтовом клиенте как черновик: остаётся нажать
    «Отправить». Получателя можно оставить пустым и указать вручную.
    """
    from email.message import EmailMessage

    message = EmailMessage()
    message["Subject"] = subject
    if recipient:
        message["To"] = recipient
    message.set_content(text)
    for path in attachments:
        mime = mimetypes.guess_type(path.name)[0] or "application/octet-stream"
        maintype, _, subtype = mime.partition("/")
        try:
            message.add_attachment(path.read_bytes(), maintype=maintype or "application",
                                   subtype=subtype or "octet-stream",
                                   filename=path.name)
        except Exception:
            continue
    return message.as_bytes()

def embedded_token() -> str:
    """Токен бота, зашитый в сборку (feedback_token.txt) или заданный окружением.

    Нужен, чтобы отчёты работали без настройки у пользователя: владелец
    присылает токен при сборке, файл кладётся рядом с EXE и в git не попадает.
    """
    token = os.environ.get("DCTOOLS_FEEDBACK_TOKEN", "").strip()
    if token:
        return token
    try:
        base = Path(getattr(sys, "_MEIPASS", Path(__file__).resolve().parent))
        path = base / "feedback_token.txt"
        if path.is_file():
            return path.read_text(encoding="utf-8").strip()
    except Exception:
        pass
    return ""


def effective_token(user_token: str) -> str:
    """Токен пользователя, а если он пуст — встроенный в сборку."""
    return (user_token or "").strip() or embedded_token()

def embedded_user_id() -> str:
    """ID получателя отчётов, зашитый в сборку (feedback_user_id.txt).

    Нужен, чтобы пользователю не требовалось настраивать, кому отправлять.
    """
    user_id = os.environ.get("DCTOOLS_FEEDBACK_USER_ID", "").strip()
    if user_id:
        return user_id
    try:
        base = Path(getattr(sys, "_MEIPASS", Path(__file__).resolve().parent))
        path = base / "feedback_user_id.txt"
        if path.is_file():
            return path.read_text(encoding="utf-8").strip()
    except Exception:
        pass
    return ""


def effective_user_id(user_id: str) -> str:
    """ID пользователя, а если он пуст — встроенный в сборку."""
    return (user_id or "").strip() or embedded_user_id()
