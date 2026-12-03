"""Разовая настройка бота MAX для формы «Сообщить об ошибке».

Что делает:
  1. Проверяет токен бота (GET /me).
  2. Ждёт команду /start от вас и вытаскивает ваш user_id.
  3. Отправляет тестовое сообщение — проверка, что бот вам пишет.
  4. Печатает токен и ID, которые нужно вставить в программу.

Токен берётся из переменной окружения MAX_BOT_TOKEN или спрашивается скрыто.

Запуск:
    set MAX_BOT_TOKEN=...
    python tools\\max_bot_setup.py

Документация: https://dev.max.ru/docs-api
"""
from __future__ import annotations

import json
import os
import sys
import time
import urllib.error
import urllib.parse
import urllib.request

MAX_API = "https://platform-api2.max.ru"


def api(path: str, token: str, *, data: bytes | None = None,
        headers: dict | None = None, method: str = "GET") -> dict:
    request_headers = {"Authorization": token}
    if headers:
        request_headers.update(headers)
    request = urllib.request.Request(
        f"{MAX_API}{path}", data=data, headers=request_headers, method=method
    )
    with urllib.request.urlopen(request, timeout=40) as response:
        body = response.read().decode("utf-8", errors="replace")
    return json.loads(body) if body else {}


def read_token() -> str:
    token = os.environ.get("MAX_BOT_TOKEN", "").strip()
    if token:
        return token
    import getpass
    return getpass.getpass("Токен бота MAX: ").strip()


def pick_user(update: dict) -> tuple[str, str] | None:
    """Достаёт (user_id, chat_id) из обновления MAX."""
    user = update.get("user") or {}
    if isinstance(user, dict) and user.get("user_id"):
        return str(user["user_id"]), str(user.get("chat_id") or user["user_id"])
    message = update.get("message") or {}
    sender = message.get("sender") or {}
    recipient = message.get("recipient") or {}
    if sender.get("user_id"):
        return str(sender["user_id"]), str(recipient.get("chat_id") or sender["user_id"])
    return None


def main() -> int:
    token = read_token()
    if not token:
        print("Токен не задан.")
        return 2

    try:
        me = api("/me", token)
    except urllib.error.HTTPError as exc:
        print(f"Токен не принят: HTTP {exc.code}")
        return 1
    except urllib.error.URLError as exc:
        print(f"Нет связи с MAX: {exc.reason}")
        return 1

    name = me.get("name") or me.get("username") or "бот"
    print(f"Токен рабочий. Бот: {name}")

    print("Откройте чат с ботом в MAX и отправьте /start.")
    print("Жду событие bot_started (до 120 секунд)…")

    user_id = chat_id = ""
    deadline = time.time() + 120
    marker = None
    while time.time() < deadline and not user_id:
        params = {"timeout": 30, "limit": 100}
        if marker:
            params["marker"] = marker
        query = urllib.parse.urlencode(params)
        try:
            payload = api(f"/updates?{query}", token)
        except urllib.error.HTTPError as exc:
            print(f"Ошибка чтения обновлений: HTTP {exc.code}")
            return 1
        marker = payload.get("marker") or marker
        for update in payload.get("updates") or []:
            found = pick_user(update)
            if found:
                user_id, chat_id = found
                print(f"Нашёл: user_id={user_id}, chat_id={chat_id}")
                break
        if not user_id:
            time.sleep(1)

    if not user_id:
        print("Не дождался /start. Напишите боту и запустите скрипт снова.")
        return 1

    print("Отправляю тестовое сообщение…")
    body = json.dumps(
        {"text": "Тест: бот DC Tools подключён, сообщения об ошибках будут приходить сюда."},
        ensure_ascii=False,
    ).encode("utf-8")
    try:
        api(f"/messages?user_id={urllib.parse.quote(user_id)}", token,
            data=body, headers={"Content-Type": "application/json"}, method="POST")
    except urllib.error.HTTPError as exc:
        print(f"Отправка не удалась: HTTP {exc.code}. "
              f"Проверьте, что вы отправили боту /start.")
        return 1
    print("Тестовое сообщение отправлено.")

    print("\nВставьте в программу (Справка → Сообщить об ошибке):")
    print(f"  Токен бота:     {token}")
    print(f"  ID получателя:  {user_id}")
    print("\nСовет: после настройки токен можно перевыпустить, если он где-то засветился.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
