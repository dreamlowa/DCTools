"""Тесты приёма заданий из MAX (без сети)."""

from __future__ import annotations

import datetime as dt
import tempfile
import unittest
from pathlib import Path

import max_bridge


def _update(text: str, user_id: str = "36091126", mid: str = "m1") -> dict:
    return {
        "update_type": "message_created",
        "timestamp": 1700000000000,
        "message": {
            "sender": {"user_id": int(user_id)},
            "body": {"mid": mid, "text": text},
        },
    }


class ExtractTasksTests(unittest.TestCase):
    def test_owner_message_becomes_task(self) -> None:
        payload = {"updates": [_update("Сделай релиз 2.0.3", mid="42")]}
        tasks = max_bridge.extract_tasks(payload, "36091126")
        self.assertEqual(len(tasks), 1)
        self.assertEqual(tasks[0]["text"], "Сделай релиз 2.0.3")
        self.assertEqual(tasks[0]["id"], "42")
        self.assertEqual(tasks[0]["timestamp"], 1700000000000)

    def test_other_users_are_ignored(self) -> None:
        payload = {"updates": [_update("чужое", user_id="999")]}
        self.assertEqual(max_bridge.extract_tasks(payload, "36091126"), [])

    def test_empty_text_and_other_updates_are_skipped(self) -> None:
        payload = {
            "updates": [
                _update("   "),
                {"update_type": "bot_started", "user": {"user_id": 36091126}},
                {"update_type": "message_edited", "message": _update("x")["message"]},
            ]
        }
        self.assertEqual(max_bridge.extract_tasks(payload, "36091126"), [])

    def test_without_update_type_message_still_works(self) -> None:
        update = _update("задание")
        update.pop("update_type")
        tasks = max_bridge.extract_tasks({"updates": [update]}, "36091126")
        self.assertEqual(len(tasks), 1)

    def test_missing_owner_returns_empty(self) -> None:
        payload = {"updates": [_update("задание")]}
        self.assertEqual(max_bridge.extract_tasks(payload, ""), [])


class InboxTests(unittest.TestCase):
    def test_appends_header_once_and_formats(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "inbox" / "max-tasks.md"
            moment = dt.datetime(2026, 12, 15, 10, 30, 0)
            n1 = max_bridge.append_tasks(
                path, [{"id": "1", "text": "Первое задание"}], moment)
            n2 = max_bridge.append_tasks(
                path, [{"id": "2", "text": "Второе задание"}], moment)
            self.assertEqual((n1, n2), (1, 1))
            content = path.read_text(encoding="utf-8")
            self.assertEqual(content.count("# Задания из MAX"), 1)
            self.assertIn("[2026-12-15 10:30:00] MAX #1", content)
            self.assertIn("Первое задание", content)
            self.assertIn("Второе задание", content)
            self.assertEqual(content.count("Статус: новое"), 2)

    def test_empty_list_writes_nothing(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "max-tasks.md"
            self.assertEqual(max_bridge.append_tasks(path, []), 0)
            self.assertFalse(path.exists())


class StateTests(unittest.TestCase):
    def test_roundtrip(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "state.json"
            max_bridge.save_state(path, {"marker": "abc"})
            self.assertEqual(max_bridge.load_state(path), {"marker": "abc"})

    def test_missing_or_broken_state(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            self.assertEqual(
                max_bridge.load_state(Path(tmp) / "нет.json"), {})
            broken = Path(tmp) / "broken.json"
            broken.write_text("не json", encoding="utf-8")
            self.assertEqual(max_bridge.load_state(broken), {})


class SplitMessageTests(unittest.TestCase):
    def test_short_text_is_single_part(self) -> None:
        self.assertEqual(max_bridge.split_message("привет"), ["привет"])

    def test_long_text_is_split_under_limit(self) -> None:
        text = "\n".join(f"строка {i}" for i in range(2000))
        parts = max_bridge.split_message(text, 4000)
        self.assertGreater(len(parts), 1)
        self.assertTrue(all(len(p) <= 4000 for p in parts))
        self.assertEqual("\n".join(parts), text)

    def test_empty_text(self) -> None:
        self.assertEqual(max_bridge.split_message("   "), [])


class CommandTests(unittest.TestCase):
    def test_parse_command(self) -> None:
        self.assertEqual(max_bridge.parse_command("/task"), "task")
        self.assertEqual(max_bridge.parse_command("/status@bot"), "status")
        self.assertEqual(max_bridge.parse_command("/TASK текст"), "task")
        self.assertEqual(max_bridge.parse_command("просто текст"), "")
        self.assertEqual(max_bridge.parse_command("/"), "")

    def test_task_command_explains_how_to_send(self) -> None:
        text = max_bridge.command_reply("task", 0)
        self.assertIn("сообщением", text)

    def test_status_command_reports_pending(self) -> None:
        self.assertIn("нет", max_bridge.command_reply("status", 0).lower())
        self.assertIn("3", max_bridge.command_reply("status", 3))

    def test_help_and_unknown(self) -> None:
        self.assertIn("/task", max_bridge.command_reply("help", 0))
        self.assertIn("/task", max_bridge.command_reply("start", 0))
        self.assertIn("Неизвестная", max_bridge.command_reply("zzz", 0))

    def test_pending_count(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "max-tasks.md"
            self.assertEqual(max_bridge.pending_count(path), 0)
            max_bridge.append_tasks(path, [
                {"id": "1", "text": "a"},
                {"id": "2", "text": "b"},
            ])
            self.assertEqual(max_bridge.pending_count(path), 2)

    def test_bot_commands_list(self) -> None:
        names = [item["name"] for item in max_bridge.BOT_COMMANDS]
        self.assertEqual(names, ["task", "status", "help"])


class StartedTests(unittest.TestCase):
    def test_owner_started(self) -> None:
        payload = {"updates": [
            {"update_type": "bot_started", "user": {"user_id": 36091126}},
        ]}
        self.assertTrue(max_bridge.extract_started(payload, "36091126"))

    def test_other_user_started_ignored(self) -> None:
        payload = {"updates": [
            {"update_type": "bot_started", "user": {"user_id": 1}},
        ]}
        self.assertFalse(max_bridge.extract_started(payload, "36091126"))
        self.assertFalse(max_bridge.extract_started({"updates": []}, "36091126"))


class AttachmentTests(unittest.TestCase):
    def _image_update(self, text: str = "") -> dict:
        update = _update(text, mid="img1")
        update["message"]["body"]["attachments"] = [
            {
                "type": "image",
                "payload": {
                    "url": "https://cdn.example/i.jpg",
                    "photo_id": 123,
                },
            }
        ]
        return update

    def test_image_without_text_is_a_task(self) -> None:
        tasks = max_bridge.extract_tasks(
            {"updates": [self._image_update()]}, "36091126")
        self.assertEqual(len(tasks), 1)
        self.assertEqual(tasks[0]["text"], "")
        self.assertEqual(len(tasks[0]["attachments"]), 1)
        self.assertEqual(tasks[0]["attachments"][0]["type"], "image")
        self.assertEqual(tasks[0]["attachments"][0]["url"],
                         "https://cdn.example/i.jpg")

    def test_text_and_attachment(self) -> None:
        tasks = max_bridge.extract_tasks(
            {"updates": [self._image_update("скрин кнопок")]}, "36091126")
        self.assertEqual(tasks[0]["text"], "скрин кнопок")
        self.assertEqual(len(tasks[0]["attachments"]), 1)

    def test_format_task_lists_saved_files(self) -> None:
        task = {
            "id": "img1",
            "text": "",
            "attachments": [
                {"type": "image", "url": "https://cdn.example/i.jpg",
                 "path": r"C:\inbox\files\a.jpg"},
            ],
        }
        text = max_bridge.format_task(task, dt.datetime(2026, 12, 15, 12, 0))
        self.assertIn("(без текста)", text)
        self.assertIn("Вложения:", text)
        self.assertIn(r"C:\inbox\files\a.jpg", text)

    def test_attachment_without_url_ignored(self) -> None:
        update = _update("текст")
        update["message"]["body"]["attachments"] = [
            {"type": "image", "payload": {"photo_id": 1}},
        ]
        tasks = max_bridge.extract_tasks({"updates": [update]}, "36091126")
        self.assertEqual(tasks[0]["attachments"], [])


class DetectExtensionTests(unittest.TestCase):
    def test_signatures_win_over_missing_content_type(self) -> None:
        self.assertEqual(max_bridge.detect_extension(b"\x89PNG\r\n\x1a\nrest"), ".png")
        self.assertEqual(max_bridge.detect_extension(b"\xff\xd8\xff\xe0data"), ".jpg")
        webp = b"RIFF\xec\x13\x00\x00WEBPVP8 rest"
        self.assertEqual(max_bridge.detect_extension(webp), ".webp")
        self.assertEqual(max_bridge.detect_extension(b"GIF89a..."), ".gif")
        self.assertEqual(max_bridge.detect_extension(b"%PDF-1.7"), ".pdf")

    def test_content_type_and_url_fallbacks(self) -> None:
        self.assertEqual(
            max_bridge.detect_extension(b"xyz", "image/png"), ".png")
        self.assertEqual(
            max_bridge.detect_extension(b"xyz", "", "https://x/y.JPEG?size=1"),
            ".jpeg")
        self.assertEqual(max_bridge.detect_extension(b"xyz"), ".bin")


if __name__ == "__main__":
    unittest.main()
