"""Тесты чтения манифеста Rust-версии (без сети и Tk)."""

import io
import json
import unittest

from rust_release import (
    FALLBACK_INSTALLER_URL,
    fetch_rust_release,
    parse_rust_manifest,
)


class ParseRustManifestTests(unittest.TestCase):
    def test_parses_version_url_and_notes(self):
        text = json.dumps(
            {
                "version": "2.0.1",
                "url": "https://github.com/o/r/releases/download/v2.0.1-rust/"
                "dctools-rust_setup.exe",
                "notes": "Обновление из приложения",
            }
        )
        info = parse_rust_manifest(text)
        self.assertEqual(info["version"], "2.0.1")
        self.assertEqual(info["notes"], "Обновление из приложения")
        self.assertTrue(info["url"].endswith("dctools-rust_setup.exe"))

    def test_notes_are_optional(self):
        text = json.dumps(
            {"version": "2.0.1", "url": "https://example.com/setup.exe"}
        )
        self.assertEqual(parse_rust_manifest(text)["notes"], "")

    def test_missing_version_is_rejected(self):
        with self.assertRaises(ValueError):
            parse_rust_manifest(json.dumps({"url": "https://example.com/s.exe"}))

    def test_non_exe_url_is_rejected(self):
        with self.assertRaises(ValueError):
            parse_rust_manifest(
                json.dumps({"version": "2.0.1", "url": "https://example.com/page"})
            )

    def test_relative_url_is_rejected(self):
        with self.assertRaises(ValueError):
            parse_rust_manifest(
                json.dumps({"version": "2.0.1", "url": "dctools-rust_setup.exe"})
            )


class FetchRustReleaseTests(unittest.TestCase):
    def _opener(self, payload: str):
        def opener(_url, timeout=0):  # noqa: ARG001 - сигнатура urllib
            return io.BytesIO(payload.encode("utf-8"))

        return opener

    def test_reads_manifest(self):
        payload = json.dumps(
            {
                "version": "2.0.1",
                "url": "https://example.com/dctools-rust_setup.exe",
                "notes": "тест",
            }
        )
        info = fetch_rust_release(opener=self._opener(payload))
        self.assertTrue(info["from_manifest"])
        self.assertEqual(info["version"], "2.0.1")

    def test_falls_back_on_network_error(self):
        def opener(_url, timeout=0):  # noqa: ARG001 - сигнатура urllib
            raise OSError("нет сети")

        info = fetch_rust_release(opener=opener)
        self.assertFalse(info["from_manifest"])
        self.assertEqual(info["url"], FALLBACK_INSTALLER_URL)
        self.assertEqual(info["version"], "")

    def test_falls_back_on_bad_json(self):
        info = fetch_rust_release(opener=self._opener("не json"))
        self.assertFalse(info["from_manifest"])
        self.assertEqual(info["url"], FALLBACK_INSTALLER_URL)


if __name__ == "__main__":
    unittest.main()
