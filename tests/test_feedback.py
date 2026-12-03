"""Юнит-тесты формы «Сообщить об ошибке» (без сети)."""
from __future__ import annotations

import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import feedback


class AttachmentKindTest(unittest.TestCase):
    def test_image_by_extension(self) -> None:
        self.assertEqual(feedback.attachment_kind(Path("photo.JPG")), "image")
        self.assertEqual(feedback.attachment_kind(Path("scan.png")), "image")

    def test_document_by_extension(self) -> None:
        self.assertEqual(feedback.attachment_kind(Path("report.pdf")), "file")
        self.assertEqual(feedback.attachment_kind(Path("log.txt")), "file")


class ValidateAttachmentsTest(unittest.TestCase):
    def test_missing_file_reported(self) -> None:
        problems = feedback.validate_attachments([Path("no-such-file.pdf")])
        self.assertTrue(any("не найден" in problem for problem in problems))

    def test_too_many_attachments(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            paths = []
            for index in range(feedback.MAX_ATTACHMENTS + 1):
                path = Path(td) / f"f{index}.txt"
                path.write_text("x", encoding="utf-8")
                paths.append(path)
            problems = feedback.validate_attachments(paths)
            self.assertTrue(any("Слишком много" in problem for problem in problems))

    def test_valid_files_pass(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            path = Path(td) / "log.txt"
            path.write_text("hello", encoding="utf-8")
            self.assertEqual(feedback.validate_attachments([path]), [])


class BuildReportTest(unittest.TestCase):
    def test_includes_topic_version_and_contact(self) -> None:
        text = feedback.build_report("Ошибка", "Не печатается этикетка", "ivan@example.ru", "1.9.0")
        self.assertIn("Тема: Ошибка", text)
        self.assertIn("Версия программы: 1.9.0", text)
        self.assertIn("Контакт: ivan@example.ru", text)
        self.assertIn("Не печатается этикетка", text)

    def test_empty_contact_omitted(self) -> None:
        text = feedback.build_report("Вопрос", "Как сохранить PNG?", "  ", "1.9.0")
        self.assertNotIn("Контакт:", text)

    def test_text_limited(self) -> None:
        text = feedback.build_report("Ошибка", "я" * 5000, "", "1.9.0")
        self.assertLessEqual(len(text), feedback.TEXT_LIMIT)


class SendFeedbackValidationTest(unittest.TestCase):
    def test_requires_token(self) -> None:
        with self.assertRaises(feedback.FeedbackError) as ctx:
            feedback.send_feedback("", "123", "text", [])
        self.assertIn("токен", str(ctx.exception).lower())

    def test_requires_user_id(self) -> None:
        with self.assertRaises(feedback.FeedbackError) as ctx:
            feedback.send_feedback("token", "", "text", [])
        self.assertIn("id", str(ctx.exception).lower())


class CheckTokenTest(unittest.TestCase):
    def test_empty_token_rejected(self) -> None:
        with self.assertRaises(feedback.FeedbackError):
            feedback.check_token("   ")

    def test_returns_bot_name(self) -> None:
        with patch.object(feedback, "_api_request",
                          return_value={"name": "DC Bot"}) as request:
            self.assertEqual(feedback.check_token(" token "), "DC Bot")
        args, kwargs = request.call_args
        self.assertEqual(kwargs.get("method"), "GET")
        self.assertEqual(kwargs.get("token"), "token")

    def test_username_fallback(self) -> None:
        with patch.object(feedback, "_api_request",
                          return_value={"username": "dc_bot"}):
            self.assertEqual(feedback.check_token("t"), "dc_bot")


class SendFeedbackSplitTest(unittest.TestCase):
    def test_images_go_with_text_documents_separate(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            image = Path(td) / "screen.png"
            image.write_bytes(b"img")
            document = Path(td) / "log.txt"
            document.write_text("log", encoding="utf-8")
            uploaded: list[str] = []
            sent: list[tuple[str, object]] = []

            def fake_upload(token: str, path: Path):
                uploaded.append(path.name)
                kind = "image" if path.suffix == ".png" else "file"
                return kind, f"tok-{path.name}"

            def fake_send(token: str, user_id: str, text: str,
                          attachments=None) -> None:
                sent.append((text, attachments))

            with patch.object(feedback, "upload_attachment",
                              side_effect=fake_upload), \
                 patch.object(feedback, "send_message", side_effect=fake_send), \
                 patch.object(feedback.time, "sleep", return_value=None):
                count = feedback.send_feedback(
                    "t", "u", "report", [image, document])

        self.assertEqual(count, 2)
        self.assertEqual(uploaded, ["screen.png", "log.txt"])
        self.assertEqual(len(sent), 2)
        self.assertEqual(sent[0][0], "report")
        self.assertEqual(
            sent[0][1],
            [{"type": "image", "payload": {"token": "tok-screen.png"}}],
        )
        self.assertIn("log.txt", sent[1][0])
        self.assertEqual(sent[1][1][0]["payload"]["token"], "tok-log.txt")


class UserIdFromUpdateTest(unittest.TestCase):
    def test_bot_started(self) -> None:
        self.assertEqual(
            feedback.user_id_from_update({"user": {"user_id": 123}}), "123")

    def test_message_sender(self) -> None:
        self.assertEqual(
            feedback.user_id_from_update(
                {"message": {"sender": {"user_id": 777}}}),
            "777",
        )

    def test_unknown_update(self) -> None:
        self.assertEqual(
            feedback.user_id_from_update({"update_type": "dialog_cleared"}), "")


class WaitForUserIdTest(unittest.TestCase):
    def test_requires_token(self) -> None:
        with self.assertRaises(feedback.FeedbackError):
            feedback.wait_for_user_id("")

    def test_returns_id_from_updates(self) -> None:
        payload = {"marker": "m", "updates": [{"user": {"user_id": 42}}]}
        with patch.object(feedback, "_api_request", return_value=payload):
            self.assertEqual(feedback.wait_for_user_id("token", timeout=5), "42")

    def test_timeout_raises(self) -> None:
        with self.assertRaises(feedback.FeedbackError):
            feedback.wait_for_user_id("token", timeout=0)


if __name__ == "__main__":
    unittest.main()
