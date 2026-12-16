"""Отправка ответа в MAX: текст с разбивкой на части до 4000 символов.

Примеры:
    python tools\\max_reply.py "Готово: обновил релиз"
    python tools\\max_reply.py --file answer.txt
    echo "текст" | python tools\\max_reply.py -

Токен бота и user_id получателя берутся из feedback_token.txt и
feedback_user_id.txt (или DCTOOLS_FEEDBACK_TOKEN / DCTOOLS_FEEDBACK_USER_ID).
"""

from __future__ import annotations

import argparse
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT))

import max_bridge  # noqa: E402
from feedback import (  # noqa: E402
    FeedbackError,
    TEXT_LIMIT,
    effective_user_id,
    embedded_token,
    send_message,
)


def main() -> int:
    parser = argparse.ArgumentParser(description="Отправить ответ в MAX")
    parser.add_argument("text", nargs="?", help="текст сообщения или - для stdin")
    parser.add_argument("--file", help="файл с текстом (UTF-8)")
    parser.add_argument("--to", default="", help="user_id получателя (по умолчанию владелец)")
    args = parser.parse_args()

    if args.file:
        text = Path(args.file).read_text(encoding="utf-8")
    elif args.text == "-":
        text = sys.stdin.read()
    elif args.text:
        text = args.text
    else:
        parser.error("нужен текст, --file или - для stdin")

    token = embedded_token()
    owner = effective_user_id(args.to)
    if not token or not owner:
        print("Нет токена бота или user_id получателя.", file=sys.stderr)
        return 2

    parts = max_bridge.split_message(text, TEXT_LIMIT)
    if not parts:
        print("Пустой текст — нечего отправлять.", file=sys.stderr)
        return 1
    sent = 0
    try:
        for part in parts:
            send_message(token, owner, part)
            sent += 1
    except FeedbackError as exc:
        print(f"Ошибка отправки: {exc}", file=sys.stderr)
        return 1
    print(f"Отправлено в MAX: {sent} сообщ.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
