"""Тесты разбора обновлений MAX для скрипта настройки бота."""
from __future__ import annotations

import importlib.util
import unittest
from pathlib import Path

_SCRIPT = Path(__file__).resolve().parents[1] / "tools" / "max_bot_setup.py"
_spec = importlib.util.spec_from_file_location("max_bot_setup", _SCRIPT)
assert _spec and _spec.loader
setup = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(setup)


class PickUserTest(unittest.TestCase):
    def test_bot_started_update(self) -> None:
        update = {
            "update_type": "bot_started",
            "user": {"user_id": 123456, "chat_id": 123456},
        }
        self.assertEqual(setup.pick_user(update), ("123456", "123456"))

    def test_message_created_uses_sender_id(self) -> None:
        update = {
            "update_type": "message_created",
            "message": {
                "sender": {"user_id": 777},
                "recipient": {"chat_id": 888},
            },
        }
        self.assertEqual(setup.pick_user(update), ("777", "888"))

    def test_unknown_update_returns_none(self) -> None:
        self.assertIsNone(setup.pick_user({"update_type": "dialog_cleared"}))


if __name__ == "__main__":
    unittest.main()
