from __future__ import annotations

import unittest

from label_specs import (
    ALL_LABEL_SIZES,
    dm_scale_for,
    float_or_none,
    parse_label_size,
    sizes_for_group,
)


class FloatOrNoneTests(unittest.TestCase):
    def test_empty(self) -> None:
        self.assertIsNone(float_or_none(""))

    def test_number(self) -> None:
        self.assertEqual(float_or_none("3.5"), 3.5)

    def test_comma_decimal(self) -> None:
        self.assertEqual(float_or_none("3,5"), 3.5)

    def test_too_small(self) -> None:
        self.assertIsNone(float_or_none("1"))

    def test_not_a_number(self) -> None:
        self.assertIsNone(float_or_none("abc"))


class ParseLabelSizeTests(unittest.TestCase):
    def test_multiply_sign(self) -> None:
        self.assertEqual(parse_label_size("58 × 40"), (58.0, 40.0))

    def test_x_separator(self) -> None:
        self.assertEqual(parse_label_size("25x25"), (25.0, 25.0))

    def test_invalid_raises(self) -> None:
        with self.assertRaises(ValueError):
            parse_label_size("58")

    def test_zero_raises(self) -> None:
        with self.assertRaises(ValueError):
            parse_label_size("0x40")


class DmScaleTests(unittest.TestCase):
    def test_thresholds(self) -> None:
        self.assertEqual(dm_scale_for(25), 4)
        self.assertEqual(dm_scale_for(40), 4)
        self.assertEqual(dm_scale_for(45), 5)
        self.assertEqual(dm_scale_for(55), 6)
        self.assertEqual(dm_scale_for(61), 8)


class SizesForGroupTests(unittest.TestCase):
    def test_default_group_has_all_sizes(self) -> None:
        self.assertEqual(sizes_for_group("— без группы —"), ALL_LABEL_SIZES)

    def test_perfume_subset(self) -> None:
        self.assertEqual(
            sizes_for_group("Духи/парфюмерия"),
            ["25 × 25", "30 × 20", "43 × 25", "58 × 40"],
        )

    def test_unknown_group_falls_back_to_all(self) -> None:
        self.assertEqual(sizes_for_group("Неизвестно"), ALL_LABEL_SIZES)


if __name__ == "__main__":
    unittest.main()
