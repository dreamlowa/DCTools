"""Тесты для scanner.py: сборка строки кода из байт (CR/CRLF, отсев мусора).

Проверяем читатель _reader: он собирает байты в строку до символа-суффикса
(CR/LF), отбрасывает пустые/мусорные строки и вызывает on_code. COM-порт не
используется — _read_byte подменяется фиксированной последовательностью.
"""
from __future__ import annotations

import threading
import unittest
from unittest.mock import patch

import scanner


class _Runner:
    """Строит объект SerialScanner без порта и прогоняет _reader по байтам."""

    def __init__(self, raw: bytes):
        self.seen: list[str] = []
        self.errors: list[str] = []
        self.sc = scanner.SerialScanner.__new__(scanner.SerialScanner)
        self.sc.port = "COM_TEST"
        self.sc.baud = scanner.SerialScanner.DEFAULT_BAUD
        self.sc.on_code = self.seen.append
        self.sc.on_error = self.errors.append
        self.sc._handle = object()
        self.sc._stop = threading.Event()
        self.sc._lock = threading.Lock()
        self.sc._thread = None
        data = iter(raw)

        def fake_read_byte() -> int | None:
            try:
                return next(data)
            except StopIteration:
                self.sc._stop.set()
                return None

        with patch.object(self.sc, "_read_byte", side_effect=fake_read_byte), \
             patch.object(self.sc, "close", return_value=None):
            self.sc._reader()

    def codes(self) -> list[str]:
        return self.seen

    def next_code(self) -> str:
        self.seen.pop(0)
        return self.seen[0] if self.seen else ""


class ReaderLineAssemblyTest(unittest.TestCase):
    def test_builds_code_on_cr_terminator(self) -> None:
        runner = _Runner(b"4607000000001\r")
        self.assertEqual(runner.codes(), ["4607000000001"])

    def test_builds_code_on_crlf_terminator(self) -> None:
        runner = _Runner(b"0123456789012\r\n")
        self.assertEqual(runner.codes(), ["0123456789012"])

    def test_multiple_codes_with_crlf_terminators(self) -> None:
        runner = _Runner(b"111\r\n222\r\n333\r\n")
        self.assertEqual(runner.codes(), ["111", "222", "333"])

    def test_cyrillic_code_decoded(self) -> None:
        runner = _Runner("этикетка\r\n".encode("utf-8"))
        self.assertEqual(runner.codes(), ["этикетка"])

    def test_drops_empty_lines_as_garbage(self) -> None:
        # \r\n\r\n — пустые строки (реальный «мусор» терминаторов) отсеиваются
        runner = _Runner(b"\r\n\r\n4607\r\n\r\n112\r\n")
        self.assertEqual(runner.codes(), ["4607", "112"])

    def test_only_terminator_yields_nothing(self) -> None:
        runner = _Runner(b"\r\n")
        self.assertEqual(runner.codes(), [])

    def test_null_bytes_within_code_kept(self) -> None:
        # нули внутри кода сохраняются; отсеивается только мусор-пустота
        runner = _Runner(b"46\x00\x01\r")
        self.assertEqual(runner.codes(), ["46\x00\x01"])

    def test_stray_byte_is_kept_as_code(self) -> None:
        # наблюдаемое поведение: _reader отсеивает только пустые строки и
        # терминаторы CR/LF; прочие «мусорные» байты события не фильтруются —
        # они декодируются и доходят до on_code
        runner = _Runner(b"4607\xff\r")
        self.assertEqual(runner.codes(), ["4607\ufffd"])


if __name__ == "__main__":
    unittest.main()