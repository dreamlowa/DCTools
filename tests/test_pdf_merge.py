"""Тесты объединения PDF: порядок, число страниц, битые файлы, имена."""
from __future__ import annotations

import tempfile
import unittest
from pathlib import Path

import pymupdf

from converter import merge_pdf_pages, merge_pdfs


def _make_pdf(path: Path, pages: int) -> Path:
    doc = pymupdf.open()
    for _ in range(pages):
        doc.new_page(width=120, height=80)
    doc.save(str(path))
    doc.close()
    return path


class MergePdfsTest(unittest.TestCase):
    def test_merges_files_in_order(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            base = Path(td)
            first = _make_pdf(base / "a.pdf", 2)
            second = _make_pdf(base / "b.pdf", 3)
            target = base / "out.pdf"
            progress = []
            pages, err, saved = merge_pdfs(
                [first, second], target,
                progress_cb=lambda done, total: progress.append((done, total)))
            self.assertEqual(pages, 5)
            self.assertEqual(err, "")
            self.assertEqual(saved, target)
            with pymupdf.open(str(target)) as doc:
                self.assertEqual(doc.page_count, 5)
            self.assertEqual(progress, [(1, 2), (2, 2)])

    def test_skips_broken_file(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            base = Path(td)
            good = _make_pdf(base / "good.pdf", 1)
            broken = base / "broken.pdf"
            broken.write_bytes(b"not a pdf")
            pages, err, saved = merge_pdfs([broken, good], base / "out.pdf")
            self.assertEqual(pages, 1)
            self.assertIn("broken.pdf", err)
            self.assertTrue(saved is not None and saved.is_file())

    def test_never_overwrites_existing_file(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            base = Path(td)
            source = _make_pdf(base / "a.pdf", 1)
            target = base / "out.pdf"
            _make_pdf(target, 1)
            pages, _err, saved = merge_pdfs([source], target)
            self.assertEqual(pages, 1)
            self.assertNotEqual(saved, target)
            self.assertTrue(saved is not None and saved.is_file())
            self.assertTrue(target.is_file())

    def test_no_readable_files(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            base = Path(td)
            broken = base / "broken.pdf"
            broken.write_bytes(b"oops")
            pages, err, saved = merge_pdfs([broken], base / "out.pdf")
            self.assertEqual(pages, 0)
            self.assertIsNone(saved)
            self.assertTrue(err)

    def test_cancel_stops_merge(self) -> None:
        import threading

        with tempfile.TemporaryDirectory() as td:
            base = Path(td)
            first = _make_pdf(base / "a.pdf", 1)
            second = _make_pdf(base / "b.pdf", 1)
            cancel = threading.Event()
            cancel.set()
            pages, err, saved = merge_pdfs(
                [first, second], base / "out.pdf", cancel_event=cancel)
            self.assertEqual(pages, 0)
            self.assertIsNone(saved)
            self.assertIn("отмен", err.lower())


class MergePagesTest(unittest.TestCase):
    def _pdf(self, path, sizes):
        doc = pymupdf.open()
        for width, height in sizes:
            doc.new_page(width=width, height=height)
        doc.save(str(path))
        doc.close()
        return path

    def test_keeps_selected_pages_and_order(self):
        with tempfile.TemporaryDirectory() as td:
            base = Path(td)
            first = self._pdf(base / "a.pdf", [(100, 50), (200, 60)])
            second = self._pdf(base / "b.pdf", [(300, 70), (400, 80)])
            target = base / "out.pdf"
            pages, err, saved = merge_pdf_pages(
                [(first, 1, 0), (second, 0, 0)], target)
            self.assertEqual(pages, 2)
            self.assertEqual(err, "")
            with pymupdf.open(str(target)) as doc:
                self.assertEqual(doc.page_count, 2)
                self.assertAlmostEqual(doc[0].rect.width, 200, delta=1)
                self.assertAlmostEqual(doc[1].rect.width, 300, delta=1)

    def test_applies_rotation(self):
        with tempfile.TemporaryDirectory() as td:
            base = Path(td)
            source = self._pdf(base / "a.pdf", [(100, 60)])
            pages, _err, saved = merge_pdf_pages(
                [(source, 0, 90)], base / "out.pdf")
            self.assertEqual(pages, 1)
            with pymupdf.open(str(saved)) as doc:
                self.assertEqual(doc[0].rotation, 90)

    def test_adds_bookmarks_per_file(self):
        with tempfile.TemporaryDirectory() as td:
            base = Path(td)
            first = self._pdf(base / "alpha.pdf", [(100, 60)])
            second = self._pdf(base / "beta.pdf", [(100, 60), (100, 60)])
            pages, _err, saved = merge_pdf_pages(
                [(first, 0, 0), (second, 0, 0), (second, 1, 0)],
                base / "out.pdf")
            self.assertEqual(pages, 3)
            with pymupdf.open(str(saved)) as doc:
                toc = doc.get_toc()
            self.assertEqual([row[1] for row in toc], ["alpha.pdf", "beta.pdf"])
            self.assertEqual([row[2] for row in toc], [1, 2])


if __name__ == "__main__":
    unittest.main()

