"""Тесты для feedback.py: ZIP/EML, send_via_server, встроенные токены."""
from __future__ import annotations

import io
import os
import tempfile
import unittest
import urllib.error
import zipfile
from email import policy
from email.parser import BytesParser
from pathlib import Path
from unittest.mock import patch

import feedback


class MakeReportZipTest(unittest.TestCase):
    def test_creates_zip_with_report_text(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            target = Path(td) / "report.zip"
            result = feedback.make_report_zip(target, "содержимое отчёта", [])
            self.assertIs(result, target)
            self.assertTrue(target.exists())
            with zipfile.ZipFile(target) as archive:
                self.assertEqual(
                    archive.read("report.txt").decode("utf-8"),
                    "содержимое отчёта",
                )

    def test_includes_existing_attachment(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            attach = Path(td) / "log.txt"
            attach.write_text("log", encoding="utf-8")
            target = Path(td) / "report.zip"
            feedback.make_report_zip(target, "текст", [attach])
            with zipfile.ZipFile(target) as archive:
                self.assertIn("log.txt", archive.namelist())
                self.assertEqual(
                    archive.read("log.txt").decode("utf-8"), "log")

    def test_missing_attachment_is_skipped(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            missing = Path(td) / "gone.txt"
            target = Path(td) / "report.zip"
            feedback.make_report_zip(target, "текст", [missing])
            with zipfile.ZipFile(target) as archive:
                self.assertIn("report.txt", archive.namelist())
                self.assertNotIn("gone.txt", archive.namelist())


class BuildEmlTest(unittest.TestCase):
    def test_bytes_with_subject_and_text(self) -> None:
        data = feedback.build_eml("тело письма", "Тема письма", "a@example.ru", [])
        self.assertIsInstance(data, bytes)
        message = BytesParser(policy=policy.default).parsebytes(data)
        self.assertEqual(message["Subject"], "Тема письма")
        self.assertIn("тело письма", message.get_body().get_content())

    def test_attachment_part_has_filename(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            attach = Path(td) / "file.txt"
            attach.write_text("hello", encoding="utf-8")
            data = feedback.build_eml("текст", "Тема", "a@example.ru", [attach])
            self.assertIn(b'filename="file.txt"', data)
            # содержимое вложения в EML уходит в base64
            self.assertIn(b"aGVsbG8=", data)

    def test_missing_attachment_is_skipped(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            missing = Path(td) / "gone.txt"
            data = feedback.build_eml("текст", "Тема", "a@example.ru", [missing])
            self.assertIn("текст".encode("utf-8"), data)
            self.assertNotIn(b"gone.txt", data)


class SendViaServerTest(unittest.TestCase):
    def _fake_response(self, payload: str) -> io.BytesIO:
        body = payload.encode("utf-8")
        fake = io.BytesIO(body)
        fake.read = lambda *a, **k: body  # response.read()
        return fake

    def test_success_returns_attachment_count(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            attach = Path(td) / "a.txt"
            attach.write_text("data", encoding="utf-8")
            with patch("feedback.urllib.request.urlopen",
                       return_value=self._fake_response(
                           '{"status":"ok"}')) as urlopen:
                result = feedback.send_via_server(
                    "http://example.test/feedback", "key", "отчёт", [attach])
            self.assertEqual(result, 1)
            request = urlopen.call_args.args[0]
            headers = {k.lower(): v for k, v in request.header_items()}
            self.assertIn(
                "multipart/form-data", headers["content-type"])

    def test_http_500_raises_feedback_error(self) -> None:
        err = urllib.error.HTTPError(
            "http://example.test/feedback", 500, "Internal Server Error", {},
            io.BytesIO(b"boom"))
        try:
            with patch("feedback.urllib.request.urlopen", side_effect=err):
                with self.assertRaises(feedback.FeedbackError) as ctx:
                    feedback.send_via_server(
                        "http://example.test/feedback", "key", "отчёт", [])
        finally:
            err.close()
        self.assertIn("500", str(ctx.exception))

    def test_network_error_raises_feedback_error(self) -> None:
        with patch("feedback.urllib.request.urlopen",
                   side_effect=urllib.error.URLError("недоступен")):
            with self.assertRaises(feedback.FeedbackError) as ctx:
                feedback.send_via_server(
                    "http://example.test/feedback", "key", "отчёт", [])
        self.assertIn("связи", str(ctx.exception))

    def test_error_status_raises_feedback_error(self) -> None:
        with patch("feedback.urllib.request.urlopen",
                   return_value=self._fake_response(
                       '{"status":"error","message":"не прошло"}')):
            with self.assertRaises(feedback.FeedbackError) as ctx:
                feedback.send_via_server(
                    "http://example.test/feedback", "key", "отчёт", [])
        self.assertIn("не прошло", str(ctx.exception))

    def test_key_header_added_only_when_key_given(self) -> None:
        with patch("feedback.urllib.request.urlopen",
                   return_value=self._fake_response(
                       '{"status":"ok"}')) as urlopen:
            feedback.send_via_server(
                "http://example.test/feedback", "sekret", "отчёт", [])
            request = urlopen.call_args.args[0]
            headers = {k.lower(): v for k, v in request.header_items()}
            self.assertEqual(headers.get("x-feedback-key"), "sekret")

        with patch("feedback.urllib.request.urlopen",
                   return_value=self._fake_response(
                       '{"status":"ok"}')) as urlopen:
            feedback.send_via_server(
                "http://example.test/feedback", "", "отчёт", [])
            request = urlopen.call_args.args[0]
            headers = {k.lower(): v for k, v in request.header_items()}
            self.assertNotIn("x-feedback-key", headers)

    def test_empty_server_url_raises(self) -> None:
        with self.assertRaises(feedback.FeedbackError):
            feedback.send_via_server("", "key", "отчёт", [])


class EmbeddedEnvTest(unittest.TestCase):
    def _patch_env(self, values: dict[str, str]):
        return patch.dict(os.environ, values, clear=True)

    def test_embedded_token_from_env(self) -> None:
        with self._patch_env({"DCTOOLS_FEEDBACK_TOKEN": "env-token "}):
            self.assertEqual(feedback.embedded_token(), "env-token")

    def test_embedded_user_id_from_env(self) -> None:
        with self._patch_env({"DCTOOLS_FEEDBACK_USER_ID": "user-42"}):
            self.assertEqual(feedback.embedded_user_id(), "user-42")

    def test_empty_env_and_no_file_returns_empty(self) -> None:
        # В рабочей папке может лежать feedback_token.txt для сборки EXE —
        # изолируем тест от реальных файлов на диске.
        with self._patch_env({}), \
             patch.object(feedback.Path, "is_file", return_value=False):
            self.assertEqual(feedback.embedded_token(), "")
            self.assertEqual(feedback.embedded_user_id(), "")


class EffectiveTest(unittest.TestCase):
    def test_token_arg_wins_over_embedded(self) -> None:
        with patch.object(feedback, "embedded_token", return_value="embedded"):
            self.assertEqual(feedback.effective_token("user-tok"), "user-tok")
            self.assertEqual(feedback.effective_token("  "), "embedded")
            self.assertEqual(feedback.effective_token(""), "embedded")

    def test_user_id_arg_wins_over_embedded(self) -> None:
        with patch.object(feedback, "embedded_user_id", return_value="embedded"):
            self.assertEqual(feedback.effective_user_id("user-id"), "user-id")
            self.assertEqual(feedback.effective_user_id(""), "embedded")


if __name__ == "__main__":
    unittest.main()