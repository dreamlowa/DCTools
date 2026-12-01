from __future__ import annotations

import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import updater
from updater_helper import replace_exe


class VersionCompareTests(unittest.TestCase):
    def test_parse_version(self) -> None:
        self.assertEqual(updater.parse_version("1.8"), (1, 8, 0))
        self.assertEqual(updater.parse_version(""), (0, 0, 0))
        self.assertEqual(updater.parse_version("1.x.3"), (1, 0, 3))

    def test_is_newer(self) -> None:
        self.assertTrue(updater.is_newer("1.8.10", "1.8.9"))
        self.assertFalse(updater.is_newer("1.8.9", "1.8.10"))
        self.assertFalse(updater.is_newer("1.8.9", "1.8.9"))


class CheckForUpdateTests(unittest.TestCase):
    def test_update_available(self) -> None:
        result = updater.check_for_update(
            {"version": "999.0.0", "url": "https://example.com/a.exe"}
        )
        self.assertEqual(result["status"], "ok")
        self.assertIsNotNone(result["update"])
        self.assertEqual(result["current"], updater.APP_VERSION)

    def test_same_version_no_update(self) -> None:
        result = updater.check_for_update(
            {"version": updater.APP_VERSION, "url": "https://example.com/a.exe"}
        )
        self.assertEqual(result["status"], "ok")
        self.assertIsNone(result["update"])

    def test_manifest_unavailable(self) -> None:
        with patch.object(updater, "fetch_manifest", return_value=None):
            result = updater.check_for_update()
        self.assertEqual(result["status"], "error")


class ReplaceExeTests(unittest.TestCase):
    def test_replaces_exe_and_removes_backup(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            exe = Path(td) / "DCTools.exe"
            new = Path(td) / "dctools_new.exe"
            exe.write_bytes(b"old")
            new.write_bytes(b"new")
            self.assertTrue(replace_exe(exe, new))
            self.assertEqual(exe.read_bytes(), b"new")
            self.assertFalse((Path(td) / "DCTools.exe.old").exists())
            self.assertFalse(new.exists())

    def test_rolls_back_when_new_file_missing(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            exe = Path(td) / "DCTools.exe"
            exe.write_bytes(b"old")
            self.assertFalse(replace_exe(exe, Path(td) / "missing.exe"))
            self.assertEqual(exe.read_bytes(), b"old")


if __name__ == "__main__":
    unittest.main()
