from __future__ import annotations

import unittest

import ui.settings as settings


class DmDefaultsTests(unittest.TestCase):
    def test_visibility_flags_default_to_shown(self) -> None:
        for key in ("dm_show_date", "dm_show_expiry", "dm_show_batch",
                    "dm_show_code", "dm_show_name", "dm_show_ki"):
            with self.subTest(key=key):
                self.assertIs(settings.DM_DEFAULTS.get(key), True)

    def test_visibility_flags_are_boolean(self) -> None:
        flags = [key for key in settings.DM_DEFAULTS
                 if key.startswith("dm_show_") and key != "dm_show_short"]
        expected = [k for k in settings.DM_DEFAULTS
                    if k.startswith("dm_show_") and k != "dm_show_short"]
        self.assertEqual(len(flags), len(expected))
        for key in flags:
            with self.subTest(key=key):
                self.assertIsInstance(settings.DM_DEFAULTS[key], bool)


if __name__ == "__main__":
    unittest.main()
