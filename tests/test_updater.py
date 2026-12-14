from __future__ import annotations

import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import updater
from updater_helper import _pid_alive, replace_exe, wait_for_app_exit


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


class RunSelfUpdateTests(unittest.TestCase):
    def test_passes_pid_and_url_to_helper(self) -> None:
        captured: dict = {}

        def fake_popen(cmd, **kwargs):
            captured["cmd"] = cmd
            return object()

        with patch.object(updater, "helper_exe_path",
                          return_value=Path("helper.exe")), \
                patch.object(updater, "app_exe_path",
                             return_value=Path("C:/apps/DCTools.exe")), \
                patch.object(updater.subprocess, "Popen",
                             side_effect=fake_popen):
            err = updater.run_self_update("C:/tmp/new.exe",
                                          "https://example.com/a.exe")

        self.assertEqual(err, "")
        cmd = captured["cmd"]
        self.assertEqual(cmd[2], "C:/tmp/new.exe")
        self.assertEqual(cmd[3], str(os.getpid()))
        self.assertEqual(cmd[4], "https://example.com/a.exe")


class WaitForAppExitTests(unittest.TestCase):
    def test_live_process_is_not_exited(self) -> None:
        self.assertFalse(wait_for_app_exit(Path("app.exe"), pid=os.getpid(),
                                           timeout=0.2))

    def test_finished_process_is_exited(self) -> None:
        proc = subprocess.Popen([sys.executable, "-c", "pass"])
        proc.wait()
        self.assertTrue(wait_for_app_exit(Path("app.exe"), pid=proc.pid,
                                          timeout=5.0))

    def test_unknown_pid_counts_as_exited(self) -> None:
        self.assertFalse(_pid_alive(999_999))


class ManifestUrlTests(unittest.TestCase):
    def test_env_override_is_used(self) -> None:
        with patch.dict(os.environ,
                        {"DCTOOLS_UPDATE_MANIFEST": "http://127.0.0.1:1/m.json"}):
            self.assertEqual(updater.manifest_url(),
                             "http://127.0.0.1:1/m.json")

    def test_default_manifest_without_env(self) -> None:
        os.environ.pop("DCTOOLS_UPDATE_MANIFEST", None)
        self.assertEqual(updater.manifest_url(), updater.UPDATE_MANIFEST_URL)


class HelperTimeoutTests(unittest.TestCase):
    def test_app_exit_wait_is_long_enough(self) -> None:
        import inspect

        default = inspect.signature(
            wait_for_app_exit).parameters["timeout"].default
        self.assertGreaterEqual(default, 120.0)


if __name__ == "__main__":
    unittest.main()
