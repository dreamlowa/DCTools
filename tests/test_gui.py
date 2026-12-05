from __future__ import annotations

import queue
import tempfile
import threading
import unittest
from pathlib import Path
from unittest.mock import Mock, patch

from converter import MarkingCode, PdfDecodeResult
from gui import ConverterGui, allocate_output_paths, default_combined_output_path


def marking_code(raw: bytes, page: int = 1) -> MarkingCode:
    return MarkingCode(
        page=page,
        gtin="04630196122994",
        serial="serial",
        crypto_key_91="key",
        crypto_code_92="code",
        raw=raw,
    )


class OutputPathTests(unittest.TestCase):
    def test_folder_default_is_named_after_folder_and_stored_inside_it(self) -> None:
        with tempfile.TemporaryDirectory() as temporary_directory:
            source = Path(temporary_directory) / "Orders"
            source.mkdir()

            self.assertEqual(
                default_combined_output_path(source),
                source / "Orders.csv",
            )

    def test_pdf_default_is_stored_next_to_pdf(self) -> None:
        with tempfile.TemporaryDirectory() as temporary_directory:
            source = Path(temporary_directory) / "order.pdf"
            source.touch()

            self.assertEqual(
                default_combined_output_path(source),
                source.with_suffix(".csv"),
            )

    def test_separate_outputs_stay_next_to_their_source_pdfs(self) -> None:
        with tempfile.TemporaryDirectory() as temporary_directory:
            root = Path(temporary_directory)
            first = root / "first" / "order.pdf"
            second = root / "second" / "order.pdf"
            first.parent.mkdir()
            second.parent.mkdir()
            first.touch()
            second.touch()

            self.assertEqual(
                allocate_output_paths([first, second]),
                [
                    (first, first.parent / "order_decoded_codes.csv"),
                    (second, second.parent / "order_decoded_codes.csv"),
                ],
            )


class CombinedCsvTests(unittest.TestCase):
    def test_enabling_merge_fills_empty_output_path(self) -> None:
        with tempfile.TemporaryDirectory() as temporary_directory:
            root = Path(temporary_directory)
            folder_source = root / "Orders"
            folder_source.mkdir()
            pdf_source = root / "order.pdf"
            pdf_source.touch()

            for source, expected in (
                (folder_source, folder_source / "Orders.csv"),
                (pdf_source, pdf_source.with_suffix(".csv")),
            ):
                with self.subTest(source=source):
                    app = ConverterGui.__new__(ConverterGui)
                    app.running = False
                    app.source_var = Mock(get=Mock(return_value=str(source)))
                    app.combined_output_var = Mock(
                        get=Mock(return_value=""), set=Mock()
                    )
                    app.merge_csv_var = Mock(get=Mock(return_value=True))
                    app.output_entry = Mock()
                    app.select_output_button = Mock()

                    app._update_output_controls()

                    app.combined_output_var.set.assert_called_once_with(str(expected))
                    app.output_entry.configure.assert_called_once_with(state="normal")
                    app.select_output_button.configure.assert_called_once_with(
                        state="normal"
                    )

    def test_batch_writes_codes_from_all_pdfs_to_one_csv(self) -> None:
        with tempfile.TemporaryDirectory() as temporary_directory:
            source = Path(temporary_directory) / "Orders"
            source.mkdir()
            first_pdf = source / "first.pdf"
            second_pdf = source / "second.pdf"
            first_pdf.touch()
            second_pdf.touch()
            output = source / "Orders.csv"
            first_code = marking_code(b"first")
            second_code = marking_code(b"second")

            app = ConverterGui.__new__(ConverterGui)
            app.events = queue.Queue()
            app.cancel_event = threading.Event()

            def decode(pdf_path: Path, **_kwargs: object) -> PdfDecodeResult:
                code = first_code if pdf_path == first_pdf else second_code
                return PdfDecodeResult(pdf_path, 1, (code,))

            with (
                patch("gui.decode_pdf", side_effect=decode),
                patch("gui.write_codes_csv") as write_csv,
            ):
                app._run_batch(source, [first_pdf, second_pdf], output, "gs")

            write_csv.assert_called_once_with(
                output,
                [first_code, second_code],
                escape_csv=False,
                escape_mode="gs",
            )

    def test_declining_overwrite_does_not_start_processing(self) -> None:
        with tempfile.TemporaryDirectory() as temporary_directory:
            source = Path(temporary_directory) / "Orders"
            source.mkdir()
            output = source / "Orders.csv"
            output.write_text("existing", encoding="utf-8")

            app = ConverterGui.__new__(ConverterGui)
            app.running = False
            app._multi_source_files = []
            app.source_var = Mock(get=Mock(return_value=str(source)))
            app.combined_output_var = Mock(get=Mock(return_value=str(output)))
            app.merge_csv_var = Mock(get=Mock(return_value=True))
            app.escape_mode_var = Mock(get=Mock(return_value="gs"))

            with (
                patch("gui.messagebox.askyesno", return_value=False) as ask,
                patch("gui.threading.Thread") as worker,
            ):
                app._start()

            ask.assert_called_once()
            worker.assert_not_called()
            self.assertEqual(output.read_text(encoding="utf-8"), "existing")

    def test_empty_combined_output_does_not_start_processing(self) -> None:
        with tempfile.TemporaryDirectory() as temporary_directory:
            source = Path(temporary_directory) / "Orders"
            source.mkdir()

            app = ConverterGui.__new__(ConverterGui)
            app.running = False
            app._multi_source_files = []
            app.source_var = Mock(get=Mock(return_value=str(source)))
            app.combined_output_var = Mock(get=Mock(return_value=""))
            app.merge_csv_var = Mock(get=Mock(return_value=True))
            app.escape_mode_var = Mock(get=Mock(return_value="gs"))

            with (
                patch("gui.messagebox.showerror") as show_error,
                patch("gui.threading.Thread") as worker,
            ):
                app._start()

            show_error.assert_called_once_with(
                "Ошибка", "Не указан путь к общему CSV-файлу"
            )
            worker.assert_not_called()


class PdfDiscoveryTests(unittest.TestCase):
    def test_finds_pdf_files_recursively_case_insensitive(self) -> None:
        from gui import find_pdf_files

        with tempfile.TemporaryDirectory() as temporary_directory:
            base = Path(temporary_directory)
            (base / "a.pdf").write_bytes(b"%PDF-1.4")
            (base / "b.PDF").write_bytes(b"%PDF-1.4")
            (base / "c.txt").write_text("x", encoding="utf-8")
            sub = base / "sub"
            sub.mkdir()
            (sub / "d.pdf").write_bytes(b"%PDF-1.4")

            found = sorted(p.name for p in find_pdf_files(base))

        self.assertEqual(found, ["a.pdf", "b.PDF", "d.pdf"])

    def test_returns_empty_for_non_pdf_file_and_missing_path(self) -> None:
        from gui import find_pdf_files

        with tempfile.TemporaryDirectory() as temporary_directory:
            base = Path(temporary_directory)
            not_pdf = base / "x.txt"
            not_pdf.write_text("x", encoding="utf-8")
            self.assertEqual(find_pdf_files(not_pdf), [])
            self.assertEqual(find_pdf_files(base / "missing"), [])


class DateValidationTests(unittest.TestCase):
    def _validate(self, text: str, date_format: str = "ММ.ГГГГ",
                  allow_future: bool = False):
        app = ConverterGui.__new__(ConverterGui)
        return app._validate_date_text(text, date_format, allow_future)

    def test_empty_date_is_allowed(self) -> None:
        self.assertIsNone(self._validate(""))

    def test_invalid_month_rejected(self) -> None:
        self.assertIsNotNone(self._validate("13.2025"))

    def test_impossible_day_rejected(self) -> None:
        self.assertIsNotNone(
            self._validate("31.02.2026", "ДД.ММ.ГГГГ"))

    def test_future_production_date_rejected(self) -> None:
        self.assertIsNotNone(
            self._validate("01.01.2099", "ДД.ММ.ГГГГ", allow_future=False))

    def test_future_expiry_date_allowed(self) -> None:
        self.assertIsNone(
            self._validate("01.01.2099", "ДД.ММ.ГГГГ", allow_future=True))

    def test_wrong_format_rejected(self) -> None:
        self.assertIsNotNone(self._validate("01.01.2026", "ММ.ГГГГ"))


class BatchFolderEventsTests(unittest.TestCase):
    def test_progress_and_done_go_through_event_queue(self) -> None:
        import queue

        app = ConverterGui.__new__(ConverterGui)
        app.events = queue.Queue()

        files = [Path(f"file{i}.txt") for i in range(3)]
        calls = {"ok": 0}

        def fake_convert(frm, to, src, target):
            calls["ok"] += 1
            if src.name == "file2.txt":
                raise RuntimeError("boom")

        app._convert_impl = fake_convert
        app._conv_unique_target = lambda src, to: src.with_suffix(".out")

        with tempfile.TemporaryDirectory() as td:
            app._work_folder([Path(td) / f.name for f in files],
                             "TXT (.txt)", "PDF (.pdf)", td)

        events = []
        while not app.events.empty():
            events.append(app.events.get_nowait())

        kinds = [kind for kind, _ in events]
        self.assertIn("conv_folder_progress", kinds)
        self.assertIn("conv_folder_status", kinds)
        self.assertIn("conv_folder_done", kinds)
        done_payload = next(p for k, p in events if k == "conv_folder_done")
        ok_count, fail_count, log_path, folder = done_payload
        self.assertEqual(ok_count, 2)
        self.assertEqual(fail_count, 1)
        self.assertTrue(log_path)
        self.assertEqual(folder, td)


class PasteIntoWidgetTests(unittest.TestCase):
    """Регрессия: Ctrl+V должен вставлять текст во все редактируемые поля.

    Ранее вставка шла через Tcl-команды ttk::entry::Paste / tk_textPaste и
    всегда гасила событие ("break"), поэтому при отсутствии команды в сборке
    Tk вставка молча не работала ни в одной вкладке."""

    @classmethod
    def setUpClass(cls) -> None:
        try:
            import tkinter as tk
        except Exception as exc:  # pragma: no cover
            raise unittest.SkipTest(f"Tk недоступен: {exc}")
        cls.tk = tk
        try:
            cls.root = tk.Tk()
        except Exception as exc:  # pragma: no cover
            raise unittest.SkipTest(f"Не удалось создать Tk-окно: {exc}")
        cls.root.withdraw()

    @classmethod
    def tearDownClass(cls) -> None:
        try:
            cls.root.destroy()
        except Exception:  # pragma: no cover
            pass

    def _set_clipboard(self, text: str) -> None:
        self.root.clipboard_clear()
        self.root.clipboard_append(text)
        self.root.update()

    def test_paste_into_entry(self) -> None:
        from tkinter import ttk

        entry = ttk.Entry(self.root)
        self._set_clipboard("PASTE-ENTRY")
        ok = ConverterGui._paste_into(entry)
        self.assertTrue(ok)
        self.assertEqual(entry.get(), "PASTE-ENTRY")
        entry.destroy()

    def test_paste_into_text(self) -> None:
        text = self.tk.Text(self.root)
        self._set_clipboard("PASTE-TEXT")
        ok = ConverterGui._paste_into(text)
        self.assertTrue(ok)
        self.assertEqual(text.get("1.0", "end").strip(), "PASTE-TEXT")
        text.destroy()

    def test_paste_replaces_selection_in_entry(self) -> None:
        from tkinter import ttk

        entry = ttk.Entry(self.root)
        entry.insert(0, "OLD")
        entry.selection_range(0, "end")
        self._set_clipboard("NEW")
        self.assertTrue(ConverterGui._paste_into(entry))
        self.assertEqual(entry.get(), "NEW")
        entry.destroy()

    def test_paste_into_readonly_returns_false(self) -> None:
        from tkinter import ttk

        combo = ttk.Combobox(self.root, state="readonly", values=("a", "b"))
        self._set_clipboard("NOPE")
        ok = ConverterGui._paste_into(combo)
        self.assertFalse(ok)
        self.assertNotEqual(combo.get(), "NOPE")
        combo.destroy()


class SelectTabTests(unittest.TestCase):
    """Регрессии v1.9.70–72: переключение вкладок через _select_tab.

    Покрывает: стартовая вкладка «PDF → CSV», смена страницы (grid_remove
    старой + grid/tkraise новой), no-op при повторном выборе, неизвестная
    вкладка, отсутствие pages, запуск живых предпросмотров."""

    def _make_app(self):
        from unittest.mock import Mock

        app = ConverterGui.__new__(ConverterGui)
        app._current_page = None
        app._refresh_nav_active = Mock()
        app._update_live_mock = Mock()
        app._schedule_et_preview = Mock()
        app.root = Mock()
        app.root.update_idletasks = Mock()
        return app

    def _make_pages(self):
        from unittest.mock import Mock

        pages = {}
        for name in ("PDF → CSV", "Этикетки DataMatrix", "Быстрый DataMatrix",
                     "Сканер", "Конвертер", "Этикетка", "Журнал"):
            page = Mock()
            page.grid = Mock()
            page.grid_remove = Mock()
            page.tkraise = Mock()
            pages[name] = page
        return pages

    def test_select_first_page_raises_no_old(self) -> None:
        app = self._make_app()
        pages = self._make_pages()
        app.pages = pages
        app._select_tab("PDF → CSV")
        # стартовая страница должна подняться и стать текущей
        pages["PDF → CSV"].grid.assert_called()
        pages["PDF → CSV"].tkraise.assert_called()
        self.assertEqual(app._current_page, "PDF → CSV")
        app._refresh_nav_active.assert_called()
        # догоняющий предпросмотр для DataMatrix/Этикетки не вызывается здесь
        app._update_live_mock.assert_not_called()
        app._schedule_et_preview.assert_not_called()

    def test_switch_removes_old_and_raises_new(self) -> None:
        app = self._make_app()
        pages = self._make_pages()
        app.pages = pages
        app._select_tab("PDF → CSV")
        app._select_tab("Сканер")
        pages["PDF → CSV"].grid_remove.assert_called()
        pages["Сканер"].grid.assert_called()
        pages["Сканер"].tkraise.assert_called()
        self.assertEqual(app._current_page, "Сканер")

    def test_same_tab_is_noop(self) -> None:
        app = self._make_app()
        pages = self._make_pages()
        app.pages = pages
        app._select_tab("PDF → CSV")
        pages["PDF → CSV"].grid_remove.reset_mock()
        pages["PDF → CSV"].tkraise.reset_mock()
        app._select_tab("PDF → CSV")
        pages["PDF → CSV"].grid_remove.assert_not_called()
        self.assertEqual(app._current_page, "PDF → CSV")

    def test_unknown_tab_returns(self) -> None:
        app = self._make_app()
        app.pages = {}
        app._select_tab("Нет такой")
        self.assertIsNone(app._current_page)

    def test_no_pages_returns(self) -> None:
        app = self._make_app()
        app._select_tab("PDF → CSV")
        self.assertIsNone(app._current_page)

    def test_datamatrix_page_triggers_live_mock(self) -> None:
        app = self._make_app()
        app.pages = self._make_pages()
        app._select_tab("Этикетки DataMatrix")
        app._update_live_mock.assert_called()

    def test_label_page_schedules_et_preview(self) -> None:
        app = self._make_app()
        app.pages = self._make_pages()
        app._select_tab("Этикетка")
        app._schedule_et_preview.assert_called()

    def test_switching_flag_reset_after_switch(self) -> None:
        """Регрессия v1.9.74: во время переключения флаг _switching_tab
        подавляет <Configure>-перерисовки, после переключения сбрасывается."""
        app = self._make_app()
        app.pages = self._make_pages()
        app._select_tab("PDF → CSV")
        self.assertEqual(getattr(app, "_switching_tab", False), False)
        app._select_tab("Сканер")
        self.assertEqual(getattr(app, "_switching_tab", False), False)
        self.assertEqual(app._current_page, "Сканер")

    def test_switching_flag_set_while_switching(self) -> None:
        """Флаг _switching_tab активен в момент выполнения grid-перестановки."""
        app = self._make_app()
        pages = self._make_pages()
        app.pages = pages
        seen_flags: list[bool] = []

        orig_grid = pages["PDF → CSV"].grid
        def tracking_grid(*a, **k):
            seen_flags.append(bool(getattr(app, "_switching_tab", False)))
            return orig_grid(*a, **k)
        pages["PDF → CSV"].grid = tracking_grid

        app._select_tab("PDF → CSV")
        # во время grid старой страницы флаг уже установлен
        self.assertIn(True, seen_flags)
        # после переключения сброшен
        self.assertFalse(getattr(app, "_switching_tab", False))


if __name__ == "__main__":
    unittest.main()
