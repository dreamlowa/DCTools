from __future__ import annotations

import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import gui


class ConfigFileNameTests(unittest.TestCase):
    def test_config_uses_program_name(self) -> None:
        self.assertEqual(gui.config_path().name, "DCTools_config.json")

    def test_log_uses_program_name(self) -> None:
        self.assertEqual(gui.log_file_path().name, "DCTools_log.txt")


class LegacyMigrationTests(unittest.TestCase):
    def test_renames_legacy_config_and_log(self) -> None:
        with tempfile.TemporaryDirectory() as temporary_directory:
            base = Path(temporary_directory)
            legacy_config = base / "PDFDataMatrixToCSV_config.json"
            legacy_log = base / "PDFDataMatrixToCSV_log.txt"
            legacy_config.write_text("{}", encoding="utf-8")
            legacy_log.write_text("log", encoding="utf-8")

            with patch.object(gui, "_app_base_dir", return_value=base):
                gui.migrate_legacy_files()

            self.assertFalse(legacy_config.exists())
            self.assertFalse(legacy_log.exists())
            self.assertTrue((base / "DCTools_config.json").is_file())
            self.assertTrue((base / "DCTools_log.txt").is_file())

    def test_keeps_existing_new_config(self) -> None:
        with tempfile.TemporaryDirectory() as temporary_directory:
            base = Path(temporary_directory)
            (base / "PDFDataMatrixToCSV_config.json").write_text("old", encoding="utf-8")
            new_config = base / "DCTools_config.json"
            new_config.write_text("new", encoding="utf-8")

            with patch.object(gui, "_app_base_dir", return_value=base):
                gui.migrate_legacy_files()

            self.assertEqual(new_config.read_text(encoding="utf-8"), "new")
            self.assertTrue((base / "PDFDataMatrixToCSV_config.json").is_file())


if __name__ == "__main__":
    unittest.main()
