"""Тесты для feedback_server/server.py: rate-limit, parse_parts, do_*."""
from __future__ import annotations

import io
import time
import unittest
from pathlib import Path
from unittest.mock import patch

import feedback_server.server as srv


class FakeResponse:
    """Поддельный ответ, сохраняющий (code, payload)."""

    def __init__(self, handler):
        self.handler = handler
        self.calls: list[tuple[int, dict]] = []

    def _json(self, code: int, payload: dict) -> None:
        self.calls.append((code, payload))

    def last(self) -> tuple[int, dict]:
        return self.calls[-1]


class RateCheckTest(unittest.TestCase):
    def setUp(self) -> None:
        srv._hits.clear()

    def test_first_rate_limit_requests_allowed(self) -> None:
        for _ in range(srv.RATE_LIMIT):
            self.assertTrue(srv._rate_check("1.2.3.4"))

    def test_over_limit_blocked(self) -> None:
        for _ in range(srv.RATE_LIMIT):
            srv._rate_check("5.6.7.8")
        self.assertFalse(srv._rate_check("5.6.7.8"))

    def test_expired_hits_release_limit(self) -> None:
        ip = "9.9.9.9"
        for _ in range(srv.RATE_LIMIT):
            srv._rate_check(ip)
        # старые записи — за пределами окна
        srv._hits[ip] = [time.time() - srv.RATE_WINDOW - 10] * srv.RATE_LIMIT
        self.assertTrue(srv._rate_check(ip))

    def test_hits_cleared_above_max_keys(self) -> None:
        srv._hits.update({f"10.0.{i}.{i}": [time.time()] for i in range(srv._HITS_MAX_KEYS + 5)})
        srv._rate_check("10.0.0.1")
        self.assertLess(len(srv._hits), srv._HITS_MAX_KEYS)


class ParsePartsTest(unittest.TestCase):
    def _multipart(self, fields: list[tuple[str, str | None, bytes | None]],
                   boundary: str = "----test") -> bytes:
        body = bytearray()
        for name, filename, data in fields:
            body += f"--{boundary}\r\n".encode()
            if filename:
                body += (f"Content-Disposition: form-data; name=\"{name}\"; "
                         f"filename=\"{filename}\"\r\n").encode()
            else:
                body += f"Content-Disposition: form-data; name=\"{name}\"\r\n".encode()
            if data is not None:
                body += b"Content-Type: application/octet-stream\r\n"
            body += b"\r\n"
            body += (data or b"")
            body += b"\r\n"
        body += f"--{boundary}--\r\n".encode()
        return bytes(body)

    def test_text_and_file_with_cyrillic_name(self) -> None:
        content_type = f"multipart/form-data; boundary=----test"
        body = self._multipart([
            ("text", None, "отчёт".encode("utf-8")),
            ("file1", "этикетка.pdf", b"%PDF-fake"),
        ])
        text, files = srv.parse_parts(content_type, body)
        self.assertEqual(text, "отчёт")
        self.assertEqual(len(files), 1)
        name, data = files[0]
        self.assertEqual(name, "этикетка.pdf")
        self.assertEqual(data, b"%PDF-fake")

    def test_without_attachments(self) -> None:
        content_type = "multipart/form-data; boundary=----test"
        body = self._multipart([("text", None, "только текст".encode("utf-8"))])
        text, files = srv.parse_parts(content_type, body)
        self.assertEqual(text, "только текст")
        self.assertEqual(files, [])

    def test_broken_multipart_does_not_crash(self) -> None:
        text, files = srv.parse_parts("multipart/form-data", b"--broken-no-end")
        # битый multipart не должен ронять сервер: пустой результат
        self.assertEqual((text, files), ("", []))


class HandlerTest(unittest.TestCase):
    def _make(self) -> tuple[srv.Handler, FakeResponse]:
        handler = srv.Handler.__new__(srv.Handler)
        handler.client_address = ("10.0.0.1", 12345)
        handler.headers = {}
        handler.rfile = io.BytesIO(b"")
        handler.wfile = io.BytesIO()
        handler.path = "/feedback"
        fake = FakeResponse(handler)
        handler._json = fake._json  # type: ignore[method-assign]
        return handler, fake

    def setUp(self) -> None:
        srv._hits.clear()

    def test_post_404_on_wrong_path(self) -> None:
        handler, fake = self._make()
        handler.path = "/other"
        with patch.object(srv, "MAX_TOKEN", "t"), \
             patch.object(srv, "MAX_USER_ID", "u"):
            handler.do_POST()
        code, payload = fake.last()
        self.assertEqual(code, 404)

    def test_post_403_wrong_key(self) -> None:
        handler, fake = self._make()
        handler.headers = {"Content-Length": "5", "X-Feedback-Key": "bad"}
        with patch.object(srv, "FEEDBACK_KEY", "right"), \
             patch.object(srv, "MAX_TOKEN", "t"), \
             patch.object(srv, "MAX_USER_ID", "u"):
            handler.path = "/feedback"
            handler.do_POST()
        code, payload = fake.last()
        self.assertEqual(code, 403)

    def test_post_413_body_too_large(self) -> None:
        handler, fake = self._make()
        handler.headers = {"Content-Length": str(srv.MAX_BODY + 1)}
        with patch.object(srv, "MAX_TOKEN", "t"), \
             patch.object(srv, "MAX_USER_ID", "u"):
            handler.do_POST()
        code, payload = fake.last()
        self.assertEqual(code, 413)

    def test_post_413_zero_length(self) -> None:
        handler, fake = self._make()
        handler.headers = {"Content-Length": "0"}
        with patch.object(srv, "MAX_TOKEN", "t"), \
             patch.object(srv, "MAX_USER_ID", "u"):
            handler.do_POST()
        code, payload = fake.last()
        self.assertEqual(code, 413)

    def test_post_400_empty_report(self) -> None:
        handler, fake = self._make()
        empty_body = (b"--x\r\nContent-Disposition: form-data; name=\"text\"\r\n"
                      b"\r\n   \r\n--x--\r\n")
        handler.headers = {
            "Content-Type": "multipart/form-data; boundary=x",
            "Content-Length": str(len(empty_body)),
        }
        handler.rfile = io.BytesIO(empty_body)
        with patch.object(srv, "MAX_TOKEN", "t"), \
             patch.object(srv, "MAX_USER_ID", "u"):
            handler.do_POST()
        code, payload = fake.last()
        self.assertEqual(code, 400)

    def test_post_429_over_rate_limit(self) -> None:
        handler, fake = self._make()
        handler.headers = {"Content-Length": "5"}
        with patch.object(srv, "MAX_TOKEN", "t"), \
             patch.object(srv, "MAX_USER_ID", "u"):
            for _ in range(srv.RATE_LIMIT):
                handler.do_POST()
            handler.do_POST()
        code, payload = fake.last()
        self.assertEqual(code, 429)

    def test_post_500_server_not_configured(self) -> None:
        handler, fake = self._make()
        handler.headers = {"Content-Length": "5"}
        with patch.object(srv, "MAX_TOKEN", ""), \
             patch.object(srv, "MAX_USER_ID", ""):
            handler.do_POST()
        code, payload = fake.last()
        self.assertEqual(code, 500)

    def test_get_health_returns_ok(self) -> None:
        handler, fake = self._make()
        handler.path = "/health"
        handler.do_GET()
        code, payload = fake.last()
        self.assertEqual(code, 200)
        self.assertEqual(payload.get("status"), "ok")

    def test_get_unknown_path_404(self) -> None:
        handler, fake = self._make()
        handler.path = "/nope"
        handler.do_GET()
        code, payload = fake.last()
        self.assertEqual(code, 404)


if __name__ == "__main__":
    unittest.main()