"""Регистрирует меню команд бота MAX (PATCH /me/commands).

Запускать после изменения списка команд в max_bridge.BOT_COMMANDS:
    .\\.venv-build\\Scripts\\python.exe tools\\max_commands.py
После этого в чате с ботом в MAX при вводе «/» доступны /task, /status, /help.
"""

from __future__ import annotations

import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT))

import max_bridge  # noqa: E402
from feedback import (  # noqa: E402
    MAX_API,
    FeedbackError,
    _api_request,
    embedded_token,
)


def main() -> int:
    token = embedded_token()
    if not token:
        print("Нет токена бота (feedback_token.txt / DCTOOLS_FEEDBACK_TOKEN).",
              file=sys.stderr)
        return 2
    body = json.dumps({"commands": max_bridge.BOT_COMMANDS},
                      ensure_ascii=False).encode("utf-8")
    try:
        result = _api_request(
            f"{MAX_API}/me/commands",
            token=token,
            data=body,
            headers={"Content-Type": "application/json"},
            method="PATCH",
        )
    except FeedbackError as exc:
        print(f"Не удалось обновить команды: {exc}", file=sys.stderr)
        return 1
    commands = result.get("commands") or []
    names = ", ".join("/" + str(item.get("name", "")) for item in commands)
    print(f"Команды бота обновлены: {names}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
