from __future__ import annotations

import unittest

from label_dates import normalize_date, validate_date_text


class ValidateDateTests(unittest.TestCase):
    def test_empty_is_allowed(self) -> None:
        self.assertIsNone(validate_date_text(""))

    def test_invalid_month(self) -> None:
        self.assertIsNotNone(validate_date_text("13.2025"))

    def test_impossible_day(self) -> None:
        self.assertIsNotNone(validate_date_text("31.02.2026", "ДД.ММ.ГГГГ"))

    def test_valid_expiry_in_past(self) -> None:
        self.assertIsNone(validate_date_text("01.01.2020", "ДД.ММ.ГГГГ"))

    def test_future_production_rejected(self) -> None:
        self.assertIsNotNone(
            validate_date_text("01.01.2099", "ДД.ММ.ГГГГ", allow_future=False))

    def test_future_expiry_allowed(self) -> None:
        self.assertIsNone(
            validate_date_text("01.01.2099", "ДД.ММ.ГГГГ", allow_future=True))

    def test_wrong_format(self) -> None:
        self.assertIsNotNone(validate_date_text("01.01.2026", "ММ.ГГГГ"))

    def test_short_month_year(self) -> None:
        self.assertIsNone(validate_date_text("05.20", "ММ.ГГ"))


class NormalizeDateTests(unittest.TestCase):
    def test_empty_stays_empty(self) -> None:
        self.assertEqual(normalize_date("", "ММ.ГГГГ"), "")

    def test_full_to_day_month_year(self) -> None:
        self.assertEqual(normalize_date("1.2.2027", "ДД.ММ.ГГГГ"), "01.02.2027")

    def test_short_to_day_month_year_adds_first_day(self) -> None:
        self.assertEqual(normalize_date("3.2027", "ДД.ММ.ГГГГ"), "01.03.2027")

    def test_short_month_year(self) -> None:
        self.assertEqual(normalize_date("2.2027", "ММ.ГГГГ"), "02.2027")

    def test_full_to_month_year(self) -> None:
        self.assertEqual(normalize_date("2.3.2027", "ММ.ГГГГ"), "03.2027")

    def test_invalid_raises(self) -> None:
        with self.assertRaises(ValueError):
            normalize_date("не дата", "ММ.ГГГГ")


if __name__ == "__main__":
    unittest.main()
