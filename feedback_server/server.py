"""Сервер отчётности DC Tools: принимает отчёт и пересылает его в MAX.

Зачем нужен: токен бота MAX хранится здесь, а не в приложении, поэтому
пользователю не нужно ничего настраивать. Приложение шлёт multipart на
/feedback, сервер загружает вложения в MAX и отправляет сообщение админу.

Запуск:
    MAX_TOKEN=... MAX_USER_ID=... FEEDBACK_KEY=... python server.py
"""
from __future__ import annotations

import hmac
import json
import mimetypes
import os
import tempfile
import time
import urllib.parse
import urllib.request
import uuid
from email import policy
from email.parser import BytesParser
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

MAX_API = "https://platform-api2.max.ru"
MAX_TOKEN = os.environ.get("MAX_TOKEN", "").strip()
MAX_USER_ID = os.environ.get("MAX_USER_ID", "").strip()
FEEDBACK_KEY = os.environ.get("FEEDBACK_KEY", "").strip()
PORT = int(os.environ.get("PORT", "8080"))
MAX_ATTACHMENTS = 12
MAX_BODY = 64 * 1024 * 1024
RATE_LIMIT = 10
RATE_WINDOW = 3600
IMAGE_SUFFIXES = {".jpg", ".jpeg", ".png", ".gif", ".bmp", ".webp", ".tif", ".tiff"}

_hits: dict[str, list[float]] = {}
_HITS_MAX_KEYS = 10000  # защита от неограниченного роста словаря при спаме


def _rate_check(ip: str) -> bool:
    """True, если запрос входит в лимит RATE_LIMIT/RATE_WINDOW.

    Чистит старые записи и ограничивает общий размер словаря, чтобы
    спам/сканирование не приводили к неограниченному росту памяти.
    """
    now = time.time()
    if len(_hits) > _HITS_MAX_KEYS:
        # если словарь разросся — сбрасываем целиком (простое и безопасное
        # решение против исчерпания памяти)
        _hits.clear()
    hits = [t for t in _hits.get(ip, []) if now - t < RATE_WINDOW]
    if len(hits) >= RATE_LIMIT:
        return False
    hits.append(now)
    # не храним пустые списки: запись без активных хитов удаляется
    if hits:
        _hits[ip] = hits
    else:
        _hits.pop(ip, None)
    return True


def api(url: str, data: bytes | None = None, headers: dict | None = None,
        method: str | None = None, timeout: float = 60.0) -> dict:
    request = urllib.request.Request(
        url, data=data, method=method,
        headers={"Authorization": MAX_TOKEN, **(headers or {})},
    )
    with urllib.request.urlopen(request, timeout=timeout) as response:
        return json.loads(response.read().decode("utf-8", "replace") or "{}")


def _token_from(payload: object) -> str:
    if isinstance(payload, dict):
        token = payload.get("token")
        if isinstance(token, str) and token:
            return token
        for value in payload.values():
            found = _token_from(value)
            if found:
                return found
    return ""


def upload_attachment(path: Path) -> tuple[str, str]:
    kind = "image" if path.suffix.lower() in IMAGE_SUFFIXES else "file"
    info = api(f"{MAX_API}/uploads?type={kind}")
    url = info.get("url")
    if not url:
        raise RuntimeError("MAX не выдал адрес загрузки")
    boundary = uuid.uuid4().hex
    mime = mimetypes.guess_type(path.name)[0] or "application/octet-stream"
    body = (
        f"--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; "
        f"filename=\"{path.name}\"\r\nContent-Type: {mime}\r\n\r\n"
    ).encode("utf-8") + path.read_bytes() + f"\r\n--{boundary}--\r\n".encode("utf-8")
    request = urllib.request.Request(
        url, data=body, method="POST",
        headers={"Content-Type": f"multipart/form-data; boundary={boundary}"},
    )
    with urllib.request.urlopen(request, timeout=180) as response:
        result = json.loads(response.read().decode("utf-8", "replace") or "{}")
    token = _token_from(result)
    if not token:
        raise RuntimeError("MAX не вернул токен вложения")
    return kind, token


def send_message(text: str, attachments: list[dict] | None = None) -> None:
    payload: dict = {"text": text[:4000]}
    if attachments:
        payload["attachments"] = attachments
    api(
        f"{MAX_API}/messages?user_id={urllib.parse.quote(MAX_USER_ID)}",
        data=json.dumps(payload).encode("utf-8"),
        headers={"Content-Type": "application/json"},
    )


def parse_parts(content_type: str, body: bytes) -> tuple[str, list[tuple[str, bytes]]]:
    message = BytesParser(policy=policy.default).parsebytes(
        b"Content-Type: " + content_type.encode("utf-8") + b"\r\n\r\n" + body
    )
    text = ""
    files: list[tuple[str, bytes]] = []
    if not message.is_multipart():
        return text, files
    for part in message.iter_parts():
        name = part.get_param("name", header="content-disposition") or ""
        data = part.get_payload(decode=True) or b""
        if name == "text":
            text = data.decode("utf-8", "replace")
        elif name.startswith("file") and data:
            files.append((part.get_filename() or f"file_{name}", data))
    return text, files


class Handler(BaseHTTPRequestHandler):
    server_version = "DCToolsFeedback/1"
    protocol_version = "HTTP/1.1"

    def _json(self, code: int, payload: dict) -> None:
        body = json.dumps(payload, ensure_ascii=False).encode("utf-8")
        self.send_response(code)
        self.send_header("Content-Type", "application/json; charset=utf-8")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self) -> None:
        if self.path.split("?")[0] == "/health":
            self._json(200, {"status": "ok", "max": bool(MAX_TOKEN and MAX_USER_ID)})
        else:
            self._json(404, {"status": "error", "message": "not found"})

    def do_POST(self) -> None:
        if self.path.split("?")[0] != "/feedback":
            self._json(404, {"status": "error", "message": "not found"})
            return
        ip = self.client_address[0]
        if not _rate_check(ip):
            self._json(429, {"status": "error", "message": "слишком много отчётов"})
            return
        if FEEDBACK_KEY:
            key = self.headers.get("X-Feedback-Key", "")
            if not hmac.compare_digest(key, FEEDBACK_KEY):
                self._json(403, {"status": "error", "message": "неверный ключ"})
                return
        if not (MAX_TOKEN and MAX_USER_ID):
            self._json(500, {"status": "error", "message": "сервер не настроен"})
            return
        length = int(self.headers.get("Content-Length") or 0)
        if length <= 0 or length > MAX_BODY:
            self._json(413, {"status": "error", "message": "слишком большой запрос"})
            return
        try:
            text, files = parse_parts(self.headers.get("Content-Type", ""),
                                      self.rfile.read(length))
            if not text.strip():
                self._json(400, {"status": "error", "message": "пустой отчёт"})
                return
            if len(files) > MAX_ATTACHMENTS:
                self._json(400, {"status": "error", "message": "слишком много вложений"})
                return
            sent = 1
            send_message(text)
            with tempfile.TemporaryDirectory() as tmp:
                images, documents = [], []
                for name, data in files:
                    path = Path(tmp) / Path(name).name
                    path.write_bytes(data)
                    kind, token = upload_attachment(path)
                    item = {"type": kind, "payload": {"token": token}}
                    (images if kind == "image" else documents).append((path.name, item))
                    time.sleep(0.4)
                if images:
                    send_message("Вложения к отчёту",
                                 [item for _, item in images])
                    sent += 1
                for name, item in documents:
                    send_message(f"Вложение к отчёту: {name}", [item])
                    sent += 1
            self._json(200, {"status": "ok", "attachments": len(files), "messages": sent})
        except Exception as exc:
            # Внутренние детали ошибки (пути, текст ответа MAX) не должны
            # утекать наружу — пишем их в лог, клиенту — общее сообщение.
            print("feedback error: %s: %s" % (type(exc).__name__, exc), flush=True)
            self._json(502, {"status": "error", "message": "ошибка обработки отчёта"})

    def log_message(self, fmt: str, *args) -> None:
        print("%s - %s" % (self.address_string(), fmt % args), flush=True)


if __name__ == "__main__":
    print(f"feedback server on :{PORT}, MAX configured: {bool(MAX_TOKEN and MAX_USER_ID)}")
    ThreadingHTTPServer(("0.0.0.0", PORT), Handler).serve_forever()
