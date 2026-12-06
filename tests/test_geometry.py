"""Тесты вписывания окна в рабочую область экрана."""
import unittest

from ui.geometry import fit_on_screen


class FitOnScreenTests(unittest.TestCase):
    def test_inside_area_kept(self):
        self.assertEqual(fit_on_screen(100, 80, 1200, 700, 0, 0, 1920, 1032),
                         (100, 80, 1200, 700))

    def test_snapped_from_far_outside(self):
        x, y, w, h = fit_on_screen(-4200, -3800, 1400, 860, 0, 0, 1920, 1032)
        self.assertEqual((x, y, w, h), (0, 0, 1400, 860))

    def test_shrinks_to_area(self):
        x, y, w, h = fit_on_screen(0, 0, 2400, 1600, 0, 0, 1920, 1032)
        self.assertEqual((w, h), (1920, 1032))
        self.assertEqual((x, y), (0, 0))

    def test_right_edge_shifted_left(self):
        x, y, w, h = fit_on_screen(1500, 100, 1000, 700, 0, 0, 1920, 1032)
        self.assertEqual(x, 920)
        self.assertEqual((y, w, h), (100, 1000, 700))

    def test_bottom_edge_shifted_up(self):
        x, y, w, h = fit_on_screen(100, 900, 1200, 700, 0, 0, 1920, 1032)
        self.assertEqual(y, 332)
        self.assertEqual((x, w, h), (100, 1200, 700))

    def test_secondary_screen_negative_origin(self):
        x, y, w, h = fit_on_screen(-2500, 100, 1200, 800, -1920, 0, 1920, 1032)
        self.assertEqual((x, y, w, h), (-1920, 100, 1200, 800))

    def test_minimum_size_does_not_force_overflow(self):
        x, y, w, h = fit_on_screen(50, 50, 900, 500, 0, 0, 800, 480, 1080, 640)
        self.assertEqual((x, y, w, h), (0, 0, 800, 480))


if __name__ == "__main__":
    unittest.main()
