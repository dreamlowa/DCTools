"""Юнит-тесты формы «Сообщить об ошибке» (без сети)."""
from __future__ import annotations

import tempfile
import unittest
from pathlib import Path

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


if __name__ == "__main__":
    unittest.main()
