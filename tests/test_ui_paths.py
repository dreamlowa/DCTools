"""Тесты единой папки сохранения (ui.paths)."""
from __future__ import annotations

import tempfile
import unittest
from pathlib import Path

from ui import paths


class FakeSettings:
    def __init__(self, data: dict | None = None) -> None:
        self._data = dict(data or {})

    def get(self, key: str, default=None):
        return self._data.get(key, default)

    def store(self, updates: dict) -> None:
        self._data.update(updates)


class OutputDirTest(unittest.TestCase):
    def test_default_is_downloads_or_home(self) -> None:
        result = paths.output_dir(FakeSettings())
        expected = paths.downloads_dir()
        self.assertEqual(result, expected)
        self.assertTrue(result.is_dir())

    def test_saved_folder_wins(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            settings = FakeSettings({"output_dir": td})
            self.assertEqual(paths.output_dir(settings), Path(td))

    def test_invalid_or_empty_folder_ignored(self) -> None:
        for value in ("", "   ", r"C:\no_such_folder_12345", 123):
            settings = FakeSettings({"output_dir": value})
            self.assertEqual(paths.output_dir(settings), paths.downloads_dir())

    def test_set_output_dir_stores_existing_only(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            settings = FakeSettings()
            paths.set_output_dir(settings, td)
            self.assertEqual(settings.get("output_dir"), str(Path(td)))
            paths.set_output_dir(settings, r"C:\no_such_folder_12345")
            self.assertEqual(settings.get("output_dir"), str(Path(td)))

    def test_default_output_joins_name(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            settings = FakeSettings({"output_dir": td})
            self.assertEqual(
                paths.default_output(settings, "x.pdf"), Path(td) / "x.pdf")


if __name__ == "__main__":
    unittest.main()
