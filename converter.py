from __future__ import annotations

import csv
import os
import string
import sys
import tempfile
import threading
from dataclasses import dataclass
from pathlib import Path
from typing import Callable

import pymupdf
from PIL import Image
import zxingcpp


GS = b"\x1d"
DEFAULT_DPIS = (216, 288, 360, 400)
GS1_X_CHARACTERS = frozenset(
    string.ascii_letters + string.digits + "!\"%&'()*+,-./:;<=>?_"
)

LogCallback = Callable[[str], None]
PageProgressCallback = Callable[[int, int], None]


class ConversionError(RuntimeError):
    pass


class ConversionCancelled(RuntimeError):
    pass


@dataclass(frozen=True)
class MarkingCode:
    page: int
    gtin: str
    serial: str
    crypto_key_91: str
    crypto_code_92: str
    raw: bytes


@dataclass(frozen=True)
class ConversionResult:
    pdf_path: Path
    csv_path: Path
    page_count: int
    code_count: int
    unique_code_count: int
    gtins: dict[str, int]


@dataclass(frozen=True)
class PdfDecodeResult:
    pdf_path: Path
    page_count: int
    codes: tuple[MarkingCode, ...]

    @property
    def code_count(self) -> int:
        return len(self.codes)

    @property
    def unique_code_count(self) -> int:
        return len({code.raw for code in self.codes})

    @property
    def gtins(self) -> dict[str, int]:
        counts: dict[str, int] = {}
        for code in self.codes:
            counts[code.gtin] = counts.get(code.gtin, 0) + 1
        return counts


def gtin_check_digit_is_valid(gtin: str) -> bool:
    if len(gtin) != 14 or not gtin.isdigit():
        return False
    body = [int(char) for char in gtin[:-1]]
    weighted_sum = sum(
        digit * (3 if (len(body) - index) % 2 else 1)
        for index, digit in enumerate(body)
    )
    return (-weighted_sum) % 10 == int(gtin[-1])


def ean13_check_digit(body: str) -> int:
    """Считает контрольную цифру EAN-13 по первым 12 знакам."""
    body = body.strip()
    if len(body) != 12 or not body.isdigit():
        raise ValueError("EAN-13 должен содержать ровно 12 цифр без контрольной")
    weighted = 0
    for i, ch in enumerate(body):
        weight = 3 if i % 2 == 1 else 1
        weighted += int(ch) * weight
    return (-weighted) % 10


def ean13_is_valid(value: str) -> bool:
    """Проверяет корректность 13-значного EAN-13 (включая контрольную цифру)."""
    value = value.strip()
    if len(value) != 13 or not value.isdigit():
        return False
    try:
        return ean13_check_digit(value[:12]) == int(value[-1])
    except ValueError:
        return False


def _validate_gs1_text(ai: str, value: str, minimum: int, maximum: int) -> None:
    if not minimum <= len(value) <= maximum:
        raise ValueError(
            f"AI {ai} length must be {minimum}..{maximum}, got {len(value)}"
        )
    invalid = sorted(set(value) - GS1_X_CHARACTERS)
    if invalid:
        rendered = ", ".join(repr(char) for char in invalid)
        raise ValueError(f"AI {ai} contains invalid GS1 characters: {rendered}")


def parse_honest_sign_code(raw: bytes, page_number: int) -> MarkingCode:
    # Honest Sign layout:
    # 01 + GTIN(14) + 21 + serial + GS + 91 + key + GS + 92 + signature
    if not raw.startswith(b"01") or len(raw) < 18:
        raise ValueError("AI 01 with a 14-digit GTIN was not found")

    gtin_bytes = raw[2:16]
    if raw[16:18] != b"21":
        raise ValueError("AI 21 was not found after AI 01")

    parts = raw[18:].split(GS)
    if len(parts) != 3:
        raise ValueError(f"expected two GS separators, found {len(parts) - 1}")

    serial_bytes, ai91_part, ai92_part = parts
    if not ai91_part.startswith(b"91"):
        raise ValueError("AI 91 was not found after the first GS separator")
    if not ai92_part.startswith(b"92"):
        raise ValueError("AI 92 was not found after the second GS separator")

    try:
        gtin = gtin_bytes.decode("ascii")
        serial = serial_bytes.decode("ascii")
        crypto_key_91 = ai91_part[2:].decode("ascii")
        crypto_code_92 = ai92_part[2:].decode("ascii")
    except UnicodeDecodeError as exc:
        raise ValueError("decoded code contains non-ASCII bytes") from exc

    if not gtin_check_digit_is_valid(gtin):
        raise ValueError(f"invalid GTIN check digit: {gtin}")
    _validate_gs1_text("21", serial, 1, 20)
    _validate_gs1_text("91", crypto_key_91, 1, 90)
    _validate_gs1_text("92", crypto_code_92, 1, 90)

    return MarkingCode(
        page=page_number,
        gtin=gtin,
        serial=serial,
        crypto_key_91=crypto_key_91,
        crypto_code_92=crypto_code_92,
        raw=raw,
    )


def render_page(page: pymupdf.Page, dpi: int) -> Image.Image:
    scale = dpi / 72
    pixmap = page.get_pixmap(
        matrix=pymupdf.Matrix(scale, scale),
        colorspace=pymupdf.csGRAY,
        alpha=False,
    )
    return Image.frombytes("L", (pixmap.width, pixmap.height), pixmap.samples)


def decode_page(
    page: pymupdf.Page,
    page_number: int,
    dpis: tuple[int, ...],
    cancel_event: threading.Event | None = None,
) -> MarkingCode:
    attempts: list[str] = []

    for dpi in dpis:
        if cancel_event is not None and cancel_event.is_set():
            raise ConversionCancelled("conversion cancelled")

        image = render_page(page, dpi)
        valid_results = [
            result for result in zxingcpp.read_barcodes(image) if result.valid
        ]
        gs1_results = [
            result
            for result in valid_results
            if result.symbology_identifier == "]d2"
        ]

        if len(gs1_results) == 1:
            return parse_honest_sign_code(gs1_results[0].bytes, page_number)
        if len(gs1_results) > 1:
            # несколько DataMatrix на странице: пробуем распарсить каждый и
            # берём первый, прошедший валидацию структуры «Честного знака».
            for result in gs1_results:
                try:
                    return parse_honest_sign_code(result.bytes, page_number)
                except Exception:
                    continue
            attempts.append(
                f"{dpi} DPI: {len(gs1_results)} GS1 DataMatrix, ни один не прошёл валидацию"
            )
            continue

        attempts.append(
            f"{dpi} DPI: valid barcodes={len(valid_results)}, "
            f"GS1 DataMatrix={len(gs1_results)}"
        )

    raise ValueError("; ".join(attempts))


GS_CHAR = "\x1d"


def full_code_str(mc: MarkingCode) -> str:
    return mc.raw.decode("ascii")


def decode_pdf_codes(
    pdf_path: Path,
    *,
    dpis: tuple[int, ...] = DEFAULT_DPIS,
    cancel_event: threading.Event | None = None,
) -> list[str]:
    """Извлекает все DataMatrix-коды из PDF как строки (GS = "\\x1d").

    В отличие от decode_pdf не проверяет структуру «Честного знака»: для
    повторной генерации этикеток код нужен ровно таким, каким он напечатан,
    даже если в нём нет AI 91/92 или используется другой набор AI.
    """
    pdf_path = pdf_path.resolve()
    if not pdf_path.is_file():
        raise ConversionError(f"PDF file not found: {pdf_path}")

    try:
        document = pymupdf.open(pdf_path)
    except Exception as exc:
        raise ConversionError(f"cannot open PDF: {exc}") from exc

    codes: list[str] = []
    with document:
        for page in document:
            if cancel_event is not None and cancel_event.is_set():
                raise ConversionCancelled("conversion cancelled")
            codes.extend(_decode_page_codes(page, dpis, cancel_event))
    return codes


def _decode_page_codes(
    page: pymupdf.Page,
    dpis: tuple[int, ...],
    cancel_event: threading.Event | None,
) -> list[str]:
    for dpi in dpis:
        if cancel_event is not None and cancel_event.is_set():
            raise ConversionCancelled("conversion cancelled")

        image = render_page(page, dpi)
        found: list[tuple[float, float, str]] = []
        seen: set[tuple[int, int, bytes]] = set()
        for result in zxingcpp.read_barcodes(image):
            if not result.valid or result.symbology_identifier != "]d2":
                continue
            payload = bytes(result.bytes or b"")
            if not payload:
                continue
            point = result.position.top_left
            key = (round(point.x / 8), round(point.y / 8), payload)
            if key in seen:
                continue
            seen.add(key)
            try:
                text = payload.decode("ascii")
            except UnicodeDecodeError:
                text = payload.decode("latin-1")
            if text:
                found.append((point.y, point.x, text))

        if found:
            found.sort(key=lambda item: (item[0], item[1]))
            return [text for _y, _x, text in found]

    return []


def apply_escape_mode(value: str, escape_mode: str) -> str:
    # "ozon" keeps the real GS symbol (ASCII 29) — Ozon requires it.
    # "1c" replaces it with visible text \x1d.
    if escape_mode == "1c":
        return value.replace(GS_CHAR, r"\x1d")
    if escape_mode == "ozon":
        return value.replace(GS_CHAR, r"\u001d")
    return value


def write_codes_csv(
    path: Path,
    codes: list[MarkingCode],
    *,
    escape_csv: bool,
    escape_mode: str = "gs",
) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    temporary_path: Path | None = None

    def transform(mc: MarkingCode) -> str:
        return apply_escape_mode(full_code_str(mc), escape_mode)

    try:
        with tempfile.NamedTemporaryFile(
            mode="w",
            encoding="utf-8-sig",
            newline="",
            prefix=f".{path.stem}_",
            suffix=".tmp",
            dir=path.parent,
            delete=False,
        ) as csv_file:
            temporary_path = Path(csv_file.name)
            if escape_csv:
                writer = csv.writer(csv_file, delimiter=",", quoting=csv.QUOTE_MINIMAL)
                writer.writerows([transform(mc)] for mc in codes)
            else:
                for mc in codes:
                    csv_file.write(transform(mc))
                    csv_file.write("\r\n")

        os.replace(temporary_path, path)
    finally:
        if temporary_path is not None and temporary_path.exists():
            temporary_path.unlink()


def write_codes_xlsx(
    path: Path,
    codes: list[MarkingCode],
    *,
    escape_mode: str = "gs",
) -> None:
    """Write all codes to a single .xlsx workbook with 10 sheets.

    Real GS (ASCII 29) cannot be stored inside an Excel cell (OpenXML forbids
    it), so in Excel the separator is written as visible text on every sheet:
    \x1d for 1C mode, \u001d for OZON mode.
    """
    import openpyxl
    from openpyxl.styles import Font, PatternFill

    sep = r"\u001d" if escape_mode == "ozon" else r"\x1d"

    def ex(mc: MarkingCode) -> str:
        return full_code_str(mc).replace(GS_CHAR, sep)

    full = [ex(mc) for mc in codes]
    gtin_list = [mc.gtin for mc in codes]
    serial_list = [mc.serial for mc in codes]
    key91_list = [mc.crypto_key_91 for mc in codes]
    crypto92_list = [mc.crypto_code_92 for mc in codes]
    ki = [full_code_str(mc).split(GS_CHAR, 1)[0] for mc in codes]
    header_fill = PatternFill("solid", fgColor="DDEBF7")
    header_font = Font(bold=True)

    gtin_counts: dict[str, int] = {}
    for g in gtin_list:
        gtin_counts[g] = gtin_counts.get(g, 0) + 1
    raw_seen: set[str] = set()
    dup_raw: set[str] = set()
    for mc in codes:
        if full_code_str(mc) in raw_seen:
            dup_raw.add(full_code_str(mc))
        raw_seen.add(full_code_str(mc))

    def make_sheet(ws, headers, rows) -> None:
        ws.append(headers)
        for c in ws[1]:
            c.font = header_font
            c.fill = header_fill
        for r in rows:
            ws.append(r)

    def crypto_ex(mc: MarkingCode) -> str:
        return f"{sep}91{mc.crypto_key_91}{sep}92{mc.crypto_code_92}"

    wb = openpyxl.Workbook()
    wb.remove(wb.active)

    # 1. Только полный код
    ws = wb.create_sheet("1. Полный код")
    make_sheet(ws, ["Код маркировки"], [[c] for c in full])

    # 2. GTIN + Серийный + Криптохвост
    ws = wb.create_sheet("2. GTIN+Серия+Хвост")
    make_sheet(
        ws,
        ["GTIN (01)", "Серийный (21)", "Криптохвост (91/92)"],
        [[g, s, crypto_ex(mc)] for g, s, mc in zip(gtin_list, serial_list, codes)],
    )

    # 3. Код идентификации
    ws = wb.create_sheet("3. Код идентификации")
    make_sheet(ws, ["Код идентификации (КИ)"], [[c] for c in ki])

    # 4. GTIN + Количество
    ws = wb.create_sheet("4. GTIN + Кол-во")
    make_sheet(ws, ["GTIN", "Кол-во"], [[g, n] for g, n in gtin_counts.items()])

    # 5. Все части по колонкам
    ws = wb.create_sheet("5. Части по колонкам")
    make_sheet(
        ws,
        ["GTIN", "Серийный", "Ключ 91", "Подпись 92"],
        [[g, s, k, c] for g, s, k, c in zip(gtin_list, serial_list, key91_list, crypto92_list)],
    )

    # 6. Полный код + Статус GTIN
    ws = wb.create_sheet("6. Код + Статус GTIN")
    make_sheet(
        ws,
        ["Код маркировки", "Статус GTIN"],
        [[c, ("OK" if gtin_check_digit_is_valid(g) else "Ошибка")]
         for c, g in zip(full, gtin_list)],
    )

    # 7. Полный код + Дубль
    ws = wb.create_sheet("7. Код + Дубль")
    make_sheet(
        ws,
        ["Код маркировки", "Дубль"],
        [[c, ("да" if full_code_str(mc) in dup_raw else "нет")] for c, mc in zip(full, codes)],
    )

    # 8. Для 1С (текст \x1d)
    ws = wb.create_sheet("8. Для 1С")
    make_sheet(ws, ["Код (для 1С)"], [[full_code_str(mc).replace(GS_CHAR, r"\x1d")] for mc in codes])

    # 9. Для OZON (текст \u001d)
    ws = wb.create_sheet("9. Для OZON")
    make_sheet(ws, ["Код (для OZON)"], [[full_code_str(mc).replace(GS_CHAR, r"\u001d")] for mc in codes])

    # 10. Номер + Полный код
    ws = wb.create_sheet("10. Номер + Код")
    make_sheet(ws, ["№", "Код маркировки"], [[i, c] for i, c in enumerate(full, start=1)])

    path.parent.mkdir(parents=True, exist_ok=True)
    wb.save(path)


def decode_pdf(
    pdf_path: Path,
    *,
    dpis: tuple[int, ...] = DEFAULT_DPIS,
    log: LogCallback | None = None,
    page_progress: PageProgressCallback | None = None,
    cancel_event: threading.Event | None = None,
    strict: bool = False,
) -> PdfDecodeResult:
    """Дekодирует все GS1 DataMatrix в PDF.

    При strict=False (по умолчанию) страницы, которые не удалось прочитать,
    не прерывают всю конвертацию — они пропускаются, а об ошибках сообщается
    через logger. При strict=True любая несчитанная страница прекращает
    обработку (предыдущее поведение).
    """
    pdf_path = pdf_path.resolve()
    logger = log or (lambda _message: None)

    if not pdf_path.is_file():
        raise ConversionError(f"PDF file not found: {pdf_path}")
    if not dpis or any(dpi < 72 for dpi in dpis):
        raise ConversionError("DPI values must be >= 72")

    try:
        document = pymupdf.open(pdf_path)
    except Exception as exc:
        raise ConversionError(f"cannot open PDF: {exc}") from exc

    codes: list[MarkingCode] = []
    errors: list[str] = []

    with document:
        page_count = len(document)
        logger(f"PDF: {pdf_path}\n")
        logger(f"Pages: {page_count}\n")

        for page_index, page in enumerate(document):
            if cancel_event is not None and cancel_event.is_set():
                raise ConversionCancelled("conversion cancelled")

            page_number = page_index + 1
            try:
                codes.append(
                    decode_page(page, page_number, dpis, cancel_event=cancel_event)
                )
            except ConversionCancelled:
                raise
            except Exception as exc:
                errors.append(f"page {page_number}: {exc}")
                if strict:
                    break
                logger(f"Предупреждение — страница {page_number} не прочитана: {exc}\n")

            if page_progress is not None:
                page_progress(page_number, page_count)
            if page_number % 25 == 0 or page_number == page_count:
                logger(f"Processed: {page_number}/{page_count}\n")

    if errors and strict:
        details = "\n".join(f"  {error}" for error in errors)
        raise ConversionError(
            f"conversion aborted; no CSV was written.\n{details}"
        )

    if cancel_event is not None and cancel_event.is_set():
        raise ConversionCancelled("conversion cancelled")

    return PdfDecodeResult(
        pdf_path=pdf_path,
        page_count=page_count,
        codes=tuple(codes),
    )


def convert_pdf(
    pdf_path: Path,
    csv_path: Path,
    *,
    dpis: tuple[int, ...] = DEFAULT_DPIS,
    log: LogCallback | None = None,
    page_progress: PageProgressCallback | None = None,
    cancel_event: threading.Event | None = None,
    escape_csv: bool = False,
    strict: bool = False,
) -> ConversionResult:
    csv_path = csv_path.resolve()
    logger = log or (lambda _message: None)
    decoded = decode_pdf(
        pdf_path,
        dpis=dpis,
        log=logger,
        page_progress=page_progress,
        cancel_event=cancel_event,
        strict=strict,
    )

    write_codes_csv(csv_path, list(decoded.codes), escape_csv=escape_csv)
    logger(f"Decoded: {decoded.code_count}\n")
    logger(f"Unique codes: {decoded.unique_code_count}\n")
    logger(f"GTIN counts: {decoded.gtins}\n")
    logger(f"CSV: {csv_path}\n")

    return ConversionResult(
        pdf_path=decoded.pdf_path,
        csv_path=csv_path,
        page_count=decoded.page_count,
        code_count=decoded.code_count,
        unique_code_count=decoded.unique_code_count,
        gtins=decoded.gtins,
    )


def find_zint_exe() -> Path | None:
    """Locate zint.exe (in _MEIPASS for PyInstaller, else alongside sources)."""
    candidates: list[Path] = []
    if getattr(sys, "frozen", False):
        candidates.append(Path(sys._MEIPASS) / "zint.exe")  # type: ignore[attr-defined]
        candidates.append(Path(sys.executable).resolve().parent / "zint.exe")
    candidates.append(Path(__file__).resolve().parent / "zint.exe")
    candidates += [
        Path("C:/Program Files/Zint/zint.exe"),
        Path("C:/Program Files (x86)/Zint/zint.exe"),
    ]
    for c in candidates:
        if c.is_file():
            return c
    return None


def add_dm_quiet_zone(png_path: Path, scale: int) -> None:
    """Добавляет вокруг DataMatrix «зону тишины» в 1 модуль по всему периметру.

    По спецификации вокруг DataMatrix обязательна белая зона тишины шириной
    не менее 1 модуля — иначе код не считывается сканером наклеенным на
    цветную поверхность. zint сам её НЕ рисует (чёрный код касается краёв
    PNG), поэтому добавляем белую кайму вручную.

    Модуль при генерации zint с флагом --scale=N равен N пикселей, поэтому
    отступ по каждой стороне равен scale пикселей.
    """
    try:
        from PIL import Image

        im = Image.open(str(png_path)).convert("RGB")
        pad = max(int(scale), 1)
        w, h = im.size
        if pad <= 0 or w <= 0 or h <= 0:
            return
        new = Image.new("RGB", (w + 2 * pad, h + 2 * pad), (255, 255, 255))
        new.paste(im, (pad, pad))
        new.save(str(png_path))
    except Exception:
        pass


def verify_datamatrix_image(
    png_path: Path,
    expected: bytes,
) -> tuple[bool, str]:
    """Самопроверка сгенерированного DataMatrix: декодирует PNG обратно
    тем же zxingcpp, что читает PDF, и сверяет байты с ожидаемым кодом.

    Возвращает (ok, detail). ok=False — либо код не распознан, либо
    распознанные байты не совпали с expected. Вызов не должен ронять
    генерацию: это предупреждение, а не фатальная ошибка.
    """
    try:
        from PIL import Image as _Img

        img = _Img.open(str(png_path)).convert("L")
        results = [r for r in zxingcpp.read_barcodes(img) if r.valid]
    except Exception as exc:
        return False, f"не удалось прочитать PNG: {exc}"

    if not results:
        return False, "DataMatrix не распознан (пустой результат)"

    dm = [r for r in results if r.symbology_identifier == "]d2"]
    if not dm:
        return False, "DataMatrix не найден (найдены другие штрихкоды)"

    got = bytes(dm[0].bytes)
    if got != expected:
        return False, (
            f"расхождение: декодировано {len(got)} байт, ожидалось {len(expected)}"
        )
    return True, ""


def parse_csv_codes(csv_text: str) -> list[str]:
    """Extract full marking codes from CSV text: one code per non-empty line.
    Comma is NOT treated as a separator (serial numbers may contain commas),
    so each physical line is read as a whole. Strips surrounding quotes and
    normalises GS separators to \\x1d."""
    import io

    lines = []
    for raw in io.StringIO(csv_text):
        cell = raw.rstrip("\r\n").strip()
        if not cell:
            continue
        # убираем обрамляющие кавычки, если есть
        if len(cell) >= 2 and cell[0] == '"' and cell[-1] == '"':
            cell = cell[1:-1]
        cell = cell.replace("\x1d", GS_CHAR).replace("\\x1d", GS_CHAR)
        if cell:
            lines.append(cell)
    return lines


_GS1_AI_LENGTHS: dict[str, int | None] = {
    "00": 18, "01": 14, "02": 14,
    "10": None, "11": 6, "12": 6, "13": 6, "15": 6, "16": 6, "17": 6,
    "20": 2, "21": None, "22": None,
    "30": None, "37": None,
    **{f"9{i}": None for i in range(0, 10)},
}


def _split_gs1_ais(full_code: str) -> list[tuple[str, str]] | None:
    """Разбирает сырой GS1-код на пары «AI — значение».

    Возвращает None, если структуру распознать не удалось (тогда вызывающий
    использует прежний жёсткий разбор 01/21/91/92)."""
    if not full_code.startswith("01") or len(full_code) < 16:
        return None

    parts: list[tuple[str, str]] = []
    index = 0
    length = len(full_code)
    while index < length:
        if full_code[index] == GS_CHAR:
            index += 1
            continue
        ai = ""
        for size in (4, 3, 2):
            candidate = full_code[index:index + size]
            if len(candidate) == size and candidate in _GS1_AI_LENGTHS:
                ai = candidate
                break
        if not ai:
            return None
        index += len(ai)
        fixed = _GS1_AI_LENGTHS[ai]
        if fixed is None:
            end = full_code.find(GS_CHAR, index)
            value = full_code[index:] if end == -1 else full_code[index:end]
            index = length if end == -1 else end
        else:
            value = full_code[index:index + fixed]
            if len(value) < fixed:
                return None
            index += fixed
        if not value:
            return None
        parts.append((ai, value))
    return parts or None


def gs1data_to_zint_data(full_code: str) -> str:
    """Convert a raw Honest Sign code (with GS separators) into Zint GS1
    input using SQUARE brackets as AI delimiters: [01]GTIN[21]SER[91]KEY[92]SIG.

    Square brackets are Zint's default AI delimiters and do NOT conflict with
    round parentheses that may legally appear inside serial numbers (AI 21) —
    unlike `--gs1parens`, which misinterprets data parentheses as AI delimiters.

    Набор AI берётся из кода как есть: если вместо 91/92 стоит другой AI
    (например 93), он сохраняется — иначе этикетка получила бы другой код.
    """
    parsed = _split_gs1_ais(full_code)
    if parsed:
        return "".join(f"[{ai}]{value}" for ai, value in parsed)
    return _gs1data_to_zint_legacy(full_code)


def _gs1data_to_zint_legacy(full_code: str) -> str:
    parts = full_code.split(GS_CHAR)
    gtin = ""
    serial = ""
    key91 = ""
    sig92 = ""
    rest = full_code
    if rest.startswith("01"):
        gtin = rest[2:16]
        rest = rest[16:]
    if rest.startswith("21"):
        serial = rest[2:]
        # serial ends at first GS
        if GS_CHAR in serial:
            serial = serial.split(GS_CHAR, 1)[0]
    if len(parts) >= 2:
        p91 = parts[1]
        if p91.startswith("91"):
            key91 = p91[2:]
    if len(parts) >= 3:
        p92 = parts[2]
        if p92.startswith("92"):
            sig92 = p92[2:]
    if not gtin:
        # fallback: assume the code already uses GS separators with AI prefixes
        out = []
        for part in full_code.split(GS_CHAR):
            out.append(part)
        return "".join("[" + p[:2] + "]" + p[2:] if len(p) > 2 else p for p in out)
    return f"[01]{gtin}[21]{serial}[91]{key91}[92]{sig92}"


def code_identification(full_code: str) -> str:
    """Возвращает укороченный код (01+GTIN+21+серия [GS] 91+ключ)
    из полного кода маркировки. Блок 91 берётся как есть, криптоблок 92
    отбрасывается."""
    parts = full_code.split(GS_CHAR)
    serial = ""
    rest = full_code
    if rest.startswith("01"):
        gtin = rest[2:16]
        rest = rest[16:]
    else:
        gtin = ""
    if rest.startswith("21"):
        serial = rest[2:]
        if GS_CHAR in serial:
            serial = serial.split(GS_CHAR, 1)[0]
    key91 = ""
    if len(parts) >= 2 and parts[1].startswith("91"):
        key91 = parts[1][2:]
    if key91:
        return f"01{gtin}21{serial}{GS_CHAR}91{key91}"
    return f"01{gtin}21{serial}"


def is_code_truncated(code: str) -> bool:
    """Проверяет, является ли код маркировки усечённым (содержит только
    код идентификации 01+GTIN+21+серия без криптохвоста 91/92).
    Такие коды не могут быть сгенерированы в полноценный DataMatrix."""
    text = code
    if text.startswith("01"):
        text = text[16:]
    if text.startswith("21"):
        text = text[2:]
    # после серии должен быть GS + 91 + ... — если нет, код обрезан
    return not (GS_CHAR in text and (GS_CHAR + "91") in text)


def gs1data_to_zint_from_short(short_code: str) -> str:
    """Строит Zint-данные для укороченного кода (01+GTIN+21+серия [GS] 91+ключ)
    в квадратных скобках — блок 91 берётся как есть, крипто 92 отбрасывается."""
    parts = short_code.split(GS_CHAR)
    gtin = ""
    serial = ""
    rest = short_code
    if rest.startswith("01"):
        gtin = rest[2:16]
        rest = rest[16:]
    if rest.startswith("21"):
        serial = rest[2:]
        if GS_CHAR in serial:
            serial = serial.split(GS_CHAR, 1)[0]
    key91 = ""
    if len(parts) >= 2 and parts[1].startswith("91"):
        key91 = parts[1][2:]
    if key91:
        return f"[01]{gtin}[21]{serial}[91]{key91}"
    return f"[01]{gtin}[21]{serial}"


def validate_code_structure(code: str) -> list[str]:
    """Проверяет структуру одного кода маркировки.
    Возвращает список найденных проблем (пустой — код корректен).
    Проверки: GTIN (14 цифр + контрольная), серия (AI 21), криптохвост
    (блоки 91 и 92)."""
    problems = []
    text = code
    if not text:
        return ["пустой код"]

    parts = text.split(GS_CHAR)
    # блок 01+GTIN
    gtin = ""
    rest = text
    if rest.startswith("01"):
        gtin = rest[2:16]
        rest = rest[16:]
    if len(gtin) != 14 or not gtin.isdigit():
        problems.append(f"GTIN должен быть 14 цифр, получено {len(gtin)}: {gtin!r}")
    elif not gtin_check_digit_is_valid(gtin):
        problems.append(f"неверная контрольная цифра GTIN: {gtin}")

    # серия (AI 21)
    if rest.startswith("21"):
        serial = rest[2:]
        if GS_CHAR in serial:
            serial = serial.split(GS_CHAR, 1)[0]
        if not serial:
            problems.append("пустой серийный номер (AI 21)")
        elif len(serial) > 20:
            problems.append(f"серийный номер слишком длинный: {len(serial)} симв. (макс. 20)")
    else:
        problems.append("нет серийного номера (AI 21)")

    # криптохвост: блоки 91 и 92
    block_texts = [p for p in parts if p.startswith(("91", "92"))]
    has91 = any(p.startswith("91") for p in block_texts)
    has92 = any(p.startswith("92") for p in block_texts)
    if not has91:
        problems.append("нет криптоключа (AI 91)")
    if not has92:
        problems.append("нет цифровой подписи (AI 92)")
    return problems


def validate_codes(codes: list[str]) -> list[dict]:
    """Проверяет список кодов маркировки и возвращает подробности по каждому.
    Каждый элемент: {"index", "code", "problems", "is_duplicate"}."""
    result = []
    seen: set[str] = set()
    for pos, code in enumerate(codes, 1):
        problems = validate_code_structure(code)
        dup = code in seen
        seen.add(code)
        if dup:
            problems.insert(0, "дубликат кода")
        result.append({
            "index": pos,
            "code": code,
            "problems": problems,
            "is_duplicate": dup,
        })
    return result


MM_PT = 72.0 / 25.4  # миллиметров в пунктах PDF


def build_label_page(
    doc: pymupdf.Document,
    zint_exe: Path,
    full_code: str,
    idx: int,
    *,
    label_w_mm: float,
    label_h_mm: float,
    heading: str = "",
    production_date: str = "",
    expiry: str = "",
    batch: str = "",
    show_date: bool = True,
    show_expiry: bool = True,
    show_batch: bool = True,
    show_code: bool = True,
    show_dm: bool = True,
    use_short: bool = False,
    scale: int = 4,
    bold_name: bool = False,
    bold_date: bool = False,
    bold_expiry: bool = False,
    bold_batch: bool = False,
    bold_code: bool = False,
    size_name: float | None = None,
    size_date: float | None = None,
    size_expiry: float | None = None,
    size_batch: float | None = None,
    size_code: float | None = None,
    code_pos: str = "center",
) -> bool:
    """Рендерит одну этикетку нужного размера.

    code_pos="center" — DataMatrix сверху, текст под ним (по умолчанию);
    "left"/"right" — DataMatrix сбоку, текст в оставшейся колонке.

    use_short=True — DataMatrix строится из укороченного кода идентификации
    (01+GTIN+21+серия, без криптохвоста 91/92), а не из полного.
    Под штрихкодом печатается текст кода, дата производства, срок годности
    и номер партии — каждое поле независимо включается/выключается флагами
    show_date/show_expiry/show_batch/show_code.

    Возвращает True, если сгенерированный DataMatrix прошёл самопроверку
    (декодировался обратно в исходный код), иначе False.
    """
    import subprocess
    import tempfile

    page = doc.new_page(width=label_w_mm * MM_PT, height=label_h_mm * MM_PT)
    w_pt = label_w_mm * MM_PT
    h_pt = label_h_mm * MM_PT

    # пунктирная обводка границы этикетки (видно края наклейки при печати)
    try:
        page.draw_rect(
            pymupdf.Rect(0.2, 0.2, w_pt - 0.2, h_pt - 0.2),
            color=(0.6, 0.6, 0.6),
            width=0.4,
            dashes="[2 2] 0",
            fill=None,
        )
    except Exception:
        pass

    # встроенный шрифт с поддержкой кириллицы
    fontfile = ""
    arialbd = ""
    for candidate in (
        r"C:/Windows/Fonts/arial.ttf",
        r"C:/Windows/Fonts/times.ttf",
    ):
        if os.path.exists(candidate):
            fontfile = candidate
            break
    if os.path.exists(r"C:/Windows/Fonts/arialbd.ttf"):
        arialbd = r"C:/Windows/Fonts/arialbd.ttf"
    if fontfile:
        page.insert_font(fontname="F0", fontfile=fontfile)
        use_font = "F0"
    else:
        use_font = "helv"
    bold_font = "F1"
    try:
        if arialbd:
            page.insert_font(fontname=bold_font, fontfile=arialbd)
        else:
            bold_font = use_font
    except Exception:
        bold_font = use_font

    if use_short:
        zint_data = gs1data_to_zint_from_short(code_identification(full_code))
    else:
        zint_data = gs1data_to_zint_data(full_code)
    with tempfile.TemporaryDirectory() as td:
        png_path = Path(td) / f"{idx}.png"
        proc = subprocess.run(
            [
                str(zint_exe), "-b", "DATAMATRIX", "--gs1", "--gssep",
                "--square", f"--scale={scale}", "-d", zint_data,
                "-o", str(png_path),
            ],
            capture_output=True,
            text=True,
            timeout=30,
            creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
        )
        if proc.returncode != 0 or not png_path.exists():
            raise RuntimeError(
                f"Ошибка генерации DataMatrix для кода {idx + 1}: {proc.stderr.strip()}"
            )
        add_dm_quiet_zone(png_path, scale)

        _code_ok = True
        try:
            if use_short:
                _expected = code_identification(full_code).encode("ascii")
            else:
                _expected = full_code.encode("ascii")
            _code_ok, _ = verify_datamatrix_image(png_path, _expected)
        except Exception:
            _code_ok = False

        img = pymupdf.open(str(png_path))
        pix = img[0].get_pixmap()
        aspect = pix.width / pix.height

        top_margin = 14
        # нижняя часть — вспомогательный текст (наименование, дата, партия, код) —
        # отображается под кодом так же, как в макете и предпросмотре.
        bottom_lines: list[str] = []
        max_chars = 38 if w_pt > 200 else 30
        if heading:
            bottom_lines.extend(
                heading[i:i + max_chars]
                for i in range(0, len(heading), max_chars)
            )
        if show_date and production_date:
            bottom_lines.append(f"Дата производства: {production_date}")
        if show_expiry and expiry:
            bottom_lines.append(f"Годен до: {expiry}")
        if show_batch and batch:
            bottom_lines.append(f"Партия: {batch}")
        if show_code:
            code_text = (code_identification(full_code) if use_short else full_code).replace(GS_CHAR, "\u29f8")
            wrapped = [
                code_text[i:i + max_chars]
                for i in range(0, len(code_text), max_chars)
            ] or [code_text]
            bottom_lines.extend(wrapped)

        # DataMatrix — сверху, крупный; текст (наименование, дата, партия) — ПОД кодом.
        import pymupdf as _mu
        # для точного измерения используем тот же шрифт, что и для печати (F0-Arial)
        _metric = _mu.Font(fontfile=fontfile) if fontfile else None
        _metric_bold = _mu.Font(fontfile=arialbd) if arialbd else _metric

        def _tw(text, fs, bold=False):
            # жирный шрифт шире обычного — измеряем тем же шрифтом, которым печатаем
            metric = _metric_bold if bold else _metric
            if metric is not None:
                return metric.text_length(text, fontsize=fs)
            return _mu.get_text_length(text, fontname='helv', fontsize=fs)

        margin = 4  # отступ по краям этикетки, pt
        box_w = max(w_pt - 2 * margin, 8)

        # 1) определяем текстовую подпись кода (дублирует сам штрихкод — её можно
        #    отбросить первой при нехватке места; сам DataMatrix рисуем ВСЕГДА)
        code_text_lines: list[str] = []
        if show_code:
            code_text = (code_identification(full_code) if use_short else full_code).replace(GS_CHAR, "\u29f8")
            code_text_lines = [code_text[i:i + max_chars] for i in range(0, len(code_text), max_chars)] or [code_text]

        # остальной текст: дата, партия, наименование
        other_lines: list[str] = [ln for ln in bottom_lines if ln not in code_text_lines]

        # группа строк по типу (для порядка снизу вверх и приоритета отбрасывания)
        name_lines: list[str] = []
        date_lines: list[str] = []
        expiry_lines: list[str] = []
        batch_lines: list[str] = []
        for ln in other_lines:
            if ln.startswith("Дата производства:"):
                date_lines.append(ln)
            elif ln.startswith("Срок годности:") or ln.startswith("Годен до:"):
                expiry_lines.append(ln)
            elif ln.startswith("Партия:"):
                batch_lines.append(ln)
            elif ln.strip():
                name_lines.append(ln)
        # подпись кода всегда в самом низу (выкидывается первой при нехватке места)
        if show_code:
            code_with_sub = code_text_lines
        else:
            code_with_sub = []

        # Боковая раскладка для неквадратных этикеток: DataMatrix слева или
        # справа, весь текст — в оставшейся колонке.
        margin = 4
        if code_pos in ("left", "right"):
            avail_h = max(h_pt - 2 * margin, 8)
            avail_w = max(w_pt - 2 * margin, 8)
            dm_h = min(avail_h, avail_w * 0.52)
            dm_w = min(dm_h * aspect, avail_w * 0.55)
            text_w = max(avail_w - dm_w - 6, 8)

            def _wrap_side(text: str, fsize: float) -> list[str]:
                if _tw(text, fsize) <= text_w:
                    return [text]
                chunks: list[str] = []
                cur = ""
                for char in text:
                    if _tw(cur + char, fsize) > text_w and cur:
                        chunks.append(cur)
                        cur = char
                    else:
                        cur += char
                if cur:
                    chunks.append(cur)
                return chunks

            def _fit_field(text: str, max_lines: int, manual) -> tuple[float, list[str]]:
                """Подбирает максимальный читаемый шрифт, при котором текст
                влезает в колонку за max_lines строк. Лучше перенести строку,
                чем ужимать текст до 3 pt — иначе на печати его не видно."""
                if manual and manual >= 2:
                    fsize = float(manual)
                    return fsize, _wrap_side(text, fsize)
                for fsize in (6.5, 6.0, 5.5, 5.0, 4.5, 4.0, 3.6):
                    lines = _wrap_side(text, fsize)
                    if len(lines) <= max_lines:
                        return fsize, lines
                return 3.4, _wrap_side(text, 3.4)

            name_rows: list[tuple[str, float, str]] = []
            for text_line in name_lines:
                fsize, chunks = _fit_field(text_line, 3, size_name)
                name_rows.extend(
                    (chunk, fsize, bold_font if bold_name else use_font)
                    for chunk in chunks
                )
            date_rows: list[tuple[str, float, str]] = []
            for text_line in date_lines:
                fsize, chunks = _fit_field(text_line, 2, size_date)
                date_rows.extend(
                    (chunk, fsize, bold_font if bold_date else use_font)
                    for chunk in chunks
                )
            expiry_rows: list[tuple[str, float, str]] = []
            for text_line in expiry_lines:
                fsize, chunks = _fit_field(text_line, 2, size_expiry)
                expiry_rows.extend(
                    (chunk, fsize, bold_font if bold_expiry else use_font)
                    for chunk in chunks
                )
            batch_rows: list[tuple[str, float, str]] = []
            for text_line in batch_lines:
                fsize, chunks = _fit_field(text_line, 2, size_batch)
                batch_rows.extend(
                    (chunk, fsize, bold_font if bold_batch else use_font)
                    for chunk in chunks
                )
            code_rows: list[tuple[str, float, str]] = []
            for text_line in code_with_sub:
                fsize, chunks = _fit_field(text_line, 4, size_code)
                code_rows.extend(
                    (chunk, fsize, bold_font if bold_code else use_font)
                    for chunk in chunks
                )

            mandatory_rows = date_rows + expiry_rows + batch_rows
            optional_name = list(name_rows)
            optional_code = list(code_rows)

            def _rows_height(rows: list[tuple[str, float, str]]) -> tuple[list[tuple[str, float, str]], float]:
                if not rows:
                    return [], 10.0
                line_h = min(10.0, max(avail_h / len(rows), 5.0))
                return rows, line_h

            rows, line_h = _rows_height(optional_name + mandatory_rows + optional_code)
            # если текст не помещается по высоте — сначала убираем подпись кода,
            # затем наименование (дата, срок и партия остаются всегда)
            while rows and len(rows) * line_h > avail_h:
                if optional_code:
                    optional_code.pop()
                elif optional_name:
                    optional_name.pop()
                else:
                    break
                rows, line_h = _rows_height(optional_name + mandatory_rows + optional_code)

            side_rows = rows
            block_h = len(side_rows) * line_h
            start_top = margin + max((avail_h - block_h) / 2, 0)

            if code_pos == "left":
                text_cx = margin + dm_w + 6 + text_w / 2
                code_x = margin
            else:
                text_cx = margin + text_w / 2
                code_x = w_pt - margin - dm_w

            for row_index, (chnk, fsize, fname) in enumerate(side_rows):
                baseline = start_top + (row_index + 1) * line_h - 2.5
                if baseline > h_pt - margin + 1:
                    break
                text_w_px = _tw(chnk, fsize)
                page.insert_text(
                    (text_cx - text_w_px / 2, baseline), chnk,
                    fontsize=fsize, fontname=fname,
                )

            if show_dm and dm_w >= 6 and dm_h >= 6:
                code_top = (h_pt - dm_h) / 2
                page.insert_image(
                    pymupdf.Rect(code_x, code_top, code_x + dm_w, code_top + dm_h),
                    filename=str(png_path),
                )
            return _code_ok

        # ЕДИНЫЙ шрифт для даты/партии/наименования. Если задан ручной размер
        # (size_date и т.п.) — используем его; иначе автоподбор, чтобы дата и
        # партия влезали в ширину без переноса (минимум 3pt).
        def _wrap_to_width(text: str, fsize: float, bold: bool = False) -> list[str]:
            """Перенос по словам; текст не должен вылезать за край этикетки."""
            limit = box_w * 0.97  # небольшой запас на кернинг и пробелы
            if _tw(text, fsize, bold) <= limit:
                return [text]
            lines: list[str] = []
            cur = ""
            for word in text.split(" "):
                trial = f"{cur} {word}".strip()
                if not cur or _tw(trial, fsize, bold) <= limit:
                    if _tw(trial, fsize, bold) <= limit:
                        cur = trial
                        continue
                if cur:
                    lines.append(cur)
                if _tw(word, fsize, bold) <= limit:
                    cur = word
                    continue
                # слово шире строки — режем по символам
                part = ""
                for ch in word:
                    if _tw(part + ch, fsize, bold) > limit and part:
                        lines.append(part)
                        part = ch
                    else:
                        part += ch
                cur = part
            if cur:
                lines.append(cur)
            return lines

        def _pick_fs(strings: list[str], manual, bold: bool, max_lines: int = 2) -> float:
            """Ручной размер уважаем, иначе берём максимальный, при котором
            строки переносятся не более чем на max_lines строк."""
            if manual and manual >= 2:
                return float(manual)
            if not strings:
                return 7.0
            fs = 7.0
            while fs >= 3.4:
                if all(len(_wrap_to_width(s, fs, bold)) <= max_lines for s in strings):
                    return round(fs, 1)
                fs -= 0.2
            return 3.4

        fs_date = _pick_fs(date_lines, size_date, bold_date)
        fs_expiry = _pick_fs(expiry_lines, size_expiry, bold_expiry)
        fs_batch = _pick_fs(batch_lines, size_batch, bold_batch)
        # если размеры заданы порознь и они различаются — это ок;
        # если нет — общий размер для даты, срока и партии
        if size_date is None and size_expiry is None and size_batch is None:
            fs_date = fs_expiry = fs_batch = min(fs_date, fs_expiry, fs_batch)
        fs_name = _pick_fs(name_lines, size_name, bold_name, 3)
        fs_code = _pick_fs(code_with_sub, size_code, bold_code, 3)

        margin = 4
        bottom_limit = h_pt - margin
        avail_w = w_pt - 2 * margin
        code_top = margin

        group_gap = 1.2  # небольшой зазор между разными полями
        gap_code_text = 6.0
        min_code_h = max(14.0, h_pt * 0.26)

        def _leading(fsize: float) -> float:
            # строки рядом, но не слипаются: чуть больше кегля
            return fsize * 1.12 + 0.8

        def _groups_at(scale: float) -> list[list[tuple[str, float, str]]]:
            """Строки текста для выбранного масштаба шрифтов.

            При уменьшении масштаба строки заново переносятся по ширине —
            часть из них может снова собраться в одну.
            """
            def make(texts: list[str], fsize: float, bold: bool) -> list[tuple[str, float, str]]:
                fs = max(fsize * scale, 2.8)
                fname = bold_font if bold else use_font
                return [
                    (chunk, fs, fname)
                    for text_line in texts
                    for chunk in _wrap_to_width(text_line, fs, bold)
                ]

            return [
                make(name_lines, fs_name, bold_name),
                make(date_lines, fs_date, bold_date),
                make(expiry_lines, fs_expiry, bold_expiry),
                make(batch_lines, fs_batch, bold_batch),
                make(code_with_sub, fs_code, bold_code),
            ]

        def _block_height(items: list[list[tuple[str, float, str]]]) -> float:
            heights = [sum(_leading(fs) for _, fs, _ in group) for group in items if group]
            return sum(heights) + group_gap * max(len(heights) - 1, 0)

        limit = bottom_limit - margin - min_code_h - gap_code_text

        # Порядок ужимания: подпись кода (дублирует штрихкод) → лёгкое
        # уменьшение шрифтов (не мельче ~4 pt) → наименование → уже крайний
        # случай, мелкий шрифт. Так код остаётся крупным и читаемым.
        scale = 1.0
        groups = _groups_at(scale)
        while _block_height(groups) > limit and groups[4]:
            groups[4].pop()
        # ужимаем до тех пор, пока строки даты/срока/партии не соберутся
        # в одну строку — рвать их переносом некрасиво и съедает место коду
        while scale > 0.7 and (
            _block_height(groups) > limit
            or len(groups[1]) > len(date_lines)
            or len(groups[2]) > len(expiry_lines)
            or len(groups[3]) > len(batch_lines)
        ):
            scale = round(max(scale - 0.05, 0.7), 2)
            groups = _groups_at(scale)
            while _block_height(groups) > limit and groups[4]:
                groups[4].pop()
        while _block_height(groups) > limit and groups[0]:
            groups[0].pop()
        while _block_height(groups) > limit and groups[0]:
            groups[0].pop()
        if os.environ.get("DM_LAYOUT_DEBUG"):
            print("DEBUG after name", scale, _block_height(groups), limit,
                  [len(g) for g in groups])
        while _block_height(groups) > limit and scale > 0.45:
            scale = round(scale - 0.05, 2)
            groups = _groups_at(scale)
            while _block_height(groups) > limit and groups[4]:
                groups[4].pop()
            while _block_height(groups) > limit and groups[0]:
                groups[0].pop()

        block_h = _block_height(groups)
        top_start = max(bottom_limit - block_h, margin)

        y = top_start
        for rows in groups:
            if not rows:
                continue
            for chnk, fsize, fname in rows:
                leading = _leading(fsize)
                baseline = y + leading - fsize * 0.28
                cw = _tw(chnk, fsize, fname == bold_font)
                page.insert_text(
                    ((w_pt - cw) / 2, baseline), chnk,
                    fontsize=fsize, fontname=fname,
                )
                y += leading
            y += group_gap

        # код занимает всё свободное место от верха до начала текста
        first_text_top = top_start if block_h else bottom_limit
        code_bottom = first_text_top - gap_code_text
        code_h = int(code_bottom - code_top)
        code_by_w = int(avail_w / aspect) if avail_w > 0 else code_h
        code_h = min(code_h, code_by_w)
        # Гарантия: низ изображения кода НИКОГДА не выходит за слот кода
        # (не пересекает текст). Даже если ограничение по ширине (code_by_w)
        # уменьшило высоту, низ кода остаётся выше первой строки текста.
        max_code_h = int(code_bottom - code_top)
        code_h = min(code_h, max_code_h)
        code_h = max(code_h, 0)
        code_w = max(int(code_h * aspect), 1)
        if show_dm and code_h >= 6 and code_w >= 6:
            code_left = (w_pt - code_w) / 2
            page.insert_image(
                pymupdf.Rect(code_left, code_top, code_left + code_w, code_top + code_h),
                filename=str(png_path),
            )
        return _code_ok


def generate_label_pdf(
    csv_text: str,
    output_pdf: Path,
    *,
    label_w_mm: float = 58.0,
    label_h_mm: float = 40.0,
    heading: str = "",
    production_date: str = "",
    expiry: str = "",
    batch: str = "",
    show_date: bool = True,
    show_expiry: bool = True,
    show_batch: bool = True,
    show_code: bool = True,
    show_dm: bool = True,
    use_short: bool = False,
    scale: int = 4,
    bold_name: bool = False,
    bold_date: bool = False,
    bold_expiry: bool = False,
    bold_batch: bool = False,
    bold_code: bool = False,
    size_name: float | None = None,
    size_date: float | None = None,
    size_expiry: float | None = None,
    size_batch: float | None = None,
    size_code: float | None = None,
    code_pos: str = "center",
    progress_cb=None,
    cancel_event=None,
) -> tuple[int, str, Path]:
    """Генерирует PDF-этикетки с DataMatrix настраиваемого размера.

    Каждая этикетка — отдельная страница. Возвращает (page_count, error, save_path),
    где save_path — реальный путь, по которому был сохранён файл (учитывает
    механизм копий с номером вместо перезаписи).
    use_short=True — из полного кода строится укороченный (код идентификации,
    без криптохвоста 91/92), для перемаркировки.
    progress_cb(done, total) — вызывается после каждой этикетки для прогресс-бара.
    """
    import tempfile

    codes = parse_csv_codes(csv_text)
    if not codes:
        return 0, "Не найдено ни одного кода в CSV-файле", output_pdf

    zint_exe = find_zint_exe()
    if zint_exe is None:
        return 0, "Не найден zint.exe. Поместите его рядом с программой.", output_pdf

    import pymupdf

    skipped: list[str] = []
    ok_count = 0
    verify_fail: list[str] = []
    doc = pymupdf.open()
    try:
        for idx, full_code in enumerate(codes):
            if cancel_event is not None and cancel_event.is_set():
                return ok_count, "Отменено пользователем", output_pdf
            try:
                ok = build_label_page(
                    doc,
                    zint_exe,
                    full_code,
                    idx,
                    label_w_mm=label_w_mm,
                    label_h_mm=label_h_mm,
                    heading=heading,
                    production_date=production_date,
                    expiry=expiry,
                    batch=batch,
                    show_date=show_date,
                    show_expiry=show_expiry,
                    show_batch=show_batch,
                    show_code=show_code,
                    show_dm=show_dm,
                    use_short=use_short,
                    scale=scale,
                    bold_name=bold_name,
                    bold_date=bold_date,
                    bold_expiry=bold_expiry,
                    bold_batch=bold_batch,
                    bold_code=bold_code,
                    size_name=size_name,
                    size_date=size_date,
                    size_expiry=size_expiry,
                    size_batch=size_batch,
                    size_code=size_code,
                    code_pos=code_pos,
                )
                ok_count += 1
                if not ok:
                    verify_fail.append(f"код {idx + 1}: DataMatrix не сошёлся при самопроверке")
                if progress_cb:
                    progress_cb(ok_count, len(codes))
            except Exception as exc:
                # build_label_page успела создать пустую страницу — удаляем её
                if len(doc) > ok_count:
                    doc.delete_page(ok_count)
                skipped.append(f"код {idx + 1}: {exc}")
                if progress_cb:
                    progress_cb(idx + 1, len(codes))
    except Exception as exc:
        return 0, f"Ошибка: {exc}", output_pdf

    page_count = ok_count
    if page_count == 0:
        if skipped:
            detail = "\n".join(skipped)
            return 0, (f"Не удалось сгенерировать ни одной этикетки "
                       f"({len(skipped)} из {len(codes)} кодов пропущено):\n{detail}"), output_pdf
        return 0, "Не удалось сгенерировать ни одной этикетки", output_pdf

    output_pdf.parent.mkdir(parents=True, exist_ok=True)
    # Если файл с таким именем уже существует — создаём копию с номером
    # по порядку (имя_1.pdf, имя_2.pdf, ...), не перезаписывая старый.
    save_path = output_pdf
    n = 1
    while save_path.exists():
        save_path = output_pdf.with_stem(f"{output_pdf.stem}_{n}")
        n += 1
    try:
        # субсеттинг шрифтов: иначе в PDF попадает весь шрифт (~1 МБ на файл)
        doc.subset_fonts()
    except Exception:
        pass
    try:
        doc.save(str(save_path), deflate_images=True, deflate_fonts=True)
    except Exception as exc:
        return 0, f"Не удалось сохранить PDF: {exc}", output_pdf

    save_note = ""
    if save_path != output_pdf:
        save_note = f"\nФайл уже существовал. Сохранено как: {save_path.name}"

    if skipped:
        detail = "\n".join(skipped)
        warning = (f"{len(skipped)} из {len(codes)} кодов пропущено "
                   f"(ошибочный формат):\n{detail}{save_note}")
        return page_count, warning, save_path

    if verify_fail:
        detail = "\n".join(verify_fail)
        warning = (f"Самопроверка: {len(verify_fail)} из {ok_count} кодов "
                   f"не прочитались обратно после генерации:\n{detail}{save_note}")
        return page_count, warning, save_path
    return page_count, save_note, save_path


def generate_codes_pdf(
    csv_text: str,
    output_pdf: Path,
    *,
    label_text: bool = True,
    scale: int = 6,
) -> tuple[int, str]:
    """Generate a PDF where each code is on its own page, as GS1 DataMatrix.

    Returns (page_count, error_or_empty).
    """
    import subprocess
    import tempfile

    codes = parse_csv_codes(csv_text)
    if not codes:
        return 0, "Не найдено ни одного кода в CSV-файле"

    zint_exe = find_zint_exe()
    if zint_exe is None:
        return 0, "Не найден zint.exe. Поместите его рядом с программой."

    import pymupdf

    doc = pymupdf.open()
    try:
        for idx, full_code in enumerate(codes):
            zint_data = gs1data_to_zint_data(full_code)
            with tempfile.TemporaryDirectory() as td:
                png_path = Path(td) / f"{idx}.png"
                proc = subprocess.run(
                    [
                        str(zint_exe), "-b", "DATAMATRIX", "--gs1", "--gssep",
                        "--square", f"--scale={scale}", "-d", zint_data,
                        "-o", str(png_path),
                    ],
                    capture_output=True,
                    text=True,
                    timeout=30,
                    creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
                )
                if proc.returncode != 0 or not png_path.exists():
                    return 0, f"Ошибка генерации DataMatrix для кода {idx + 1}: {proc.stderr.strip()}"
                add_dm_quiet_zone(png_path, scale)

                page = doc.new_page(width=595, height=842)
                page.insert_image(pymupdf.Rect(197, 220, 398, 421), filename=str(png_path))
                if label_text:
                    y = 500
                    display = full_code.replace(GS_CHAR, "\u29f8")
                    for j in range(0, len(display), 38):
                        page.insert_text((135, y), display[j:j + 38], fontsize=7, fontname="helv")
                        y += 12
    except Exception as exc:
        return 0, f"Ошибка: {exc}"
    finally:
        pass

    output_pdf.parent.mkdir(parents=True, exist_ok=True)
    doc.save(str(output_pdf))
    return doc.page_count, ""


def export_labels_png(
    csv_text: str,
    output_dir: Path,
    *,
    label_w_mm: float = 58.0,
    label_h_mm: float = 40.0,
    heading: str = "",
    production_date: str = "",
    expiry: str = "",
    batch: str = "",
    show_date: bool = True,
    show_expiry: bool = True,
    show_batch: bool = True,
    show_code: bool = True,
    use_short: bool = False,
    dpi: int = 300,
    bold_name: bool = False,
    bold_date: bool = False,
    bold_expiry: bool = False,
    bold_batch: bool = False,
    bold_code: bool = False,
    size_name: float | None = None,
    size_date: float | None = None,
    size_expiry: float | None = None,
    size_batch: float | None = None,
    size_code: float | None = None,
    code_pos: str = "center",
    progress_cb=None,
    cancel_event=None,
) -> tuple[int, str]:
    """Экспортирует каждую этикетку как отдельный PNG-файл.

    Возвращает (число созданных файлов, ошибка_или_пусто). Каждая этикетка
    отрисовывается из PDF-страницы с указанным DPI.
    """
    from PIL import Image

    tmp_pdf = output_dir / "__delfin_tmp.pdf"
    # Удаляем устаревший временный PDF, чтобы generate_label_pdf сохранил
    # файл ровно под этим именем (без суффикса _1, _2) и вернул его в save_path.
    try:
        if tmp_pdf.exists():
            tmp_pdf.unlink()
    except OSError:
        pass
    pages, err, save_path = generate_label_pdf(
        csv_text,
        tmp_pdf,
        label_w_mm=label_w_mm,
        label_h_mm=label_h_mm,
        heading=heading,
        production_date=production_date,
        expiry=expiry,
        batch=batch,
        show_date=show_date,
        show_expiry=show_expiry,
        show_batch=show_batch,
        show_code=show_code,
        use_short=use_short,
        scale=6,
        bold_name=bold_name,
        bold_date=bold_date,
        bold_expiry=bold_expiry,
        bold_batch=bold_batch,
        bold_code=bold_code,
        size_name=size_name,
        size_date=size_date,
        size_expiry=size_expiry,
        size_batch=size_batch,
        size_code=size_code,
        code_pos=code_pos,
        progress_cb=progress_cb,
        cancel_event=cancel_event,
    )
    if err and pages == 0:
        return 0, err

    import pymupdf

    output_dir.mkdir(parents=True, exist_ok=True)
    # открываем именно тот файл, который реально создан (мог быть суффикс _1, _2)
    rendered_pdf = save_path if save_path is not None and save_path.exists() else tmp_pdf
    doc = pymupdf.open(str(rendered_pdf))
    saved = 0
    try:
        for i in range(len(doc)):
            if cancel_event is not None and cancel_event.is_set():
                return saved, "Отменено пользователем"
            pix = doc[i].get_pixmap(dpi=dpi)
            img = Image.frombytes("RGB", (pix.width, pix.height), pix.samples)
            out_file = output_dir / f"etiketa_{i + 1:04d}.png"
            img.save(str(out_file))
            saved += 1
            if progress_cb:
                progress_cb(i + 1, len(doc))
    finally:
        doc.close()
        # удаляем и временный PDF (если сохранялся под исходным именем),
        # и возможную копию с номером (save_path вроде __delfin_tmp_1.pdf)
        for candidate in {tmp_pdf, rendered_pdf}:
            try:
                candidate.unlink()
            except OSError:
                pass
    return saved, ""


def generate_ean_label_pdf(
    output_pdf: Path,
    *,
    label_w_mm: float = 30.0,
    label_h_mm: float = 20.0,
    gtin: str = "",
    name: str = "",
    production_date: str = "",
    expiry: str = "",
    batch: str = "",
    heading: str = "",
    bold_name: bool = False,
    bold_date: bool = False,
    bold_expiry: bool = False,
    bold_batch: bool = False,
    size_name: float | None = None,
    size_date: float | None = None,
    size_expiry: float | None = None,
    size_batch: float | None = None,
    show_barcode: bool = True,
    draw_border: bool = False,
) -> tuple[int, str, Path]:
    """Генерирует PDF с одной этикеткой EAN-13 размером label_w×label_h мм.

    На этикетке по центру размещаются:
      - штрих-код EAN-13 (если передан gtin);
      - текстовый GTIN под штрих-кодом (опционально);
      - наименование (опционально);
      - «Дата производства: <дата>» (если задана);
      - «Годен до: <дата>» (если задан);
      - «Партия: <партия>» (если задана).
    Поддерживаются начертание (жирное) и размер шрифта для полей.
    Все элементы центрируются по горизонтали и сбалансированы по вертикали.

    Возвращает (page_count, error, save_path), save_path учитывает копии с номером.
    """
    import tempfile
    import subprocess

    if not (production_date or expiry or gtin or name):
        return 0, "Заполните хотя бы одно поле (GTIN, дату или срок).", output_pdf

    zint_exe = find_zint_exe()
    if zint_exe is None:
        return 0, "Не найден zint.exe. Поместите его рядом с программой.", output_pdf

    import pymupdf

    doc = pymupdf.open()
    try:
        page = doc.new_page(width=label_w_mm * MM_PT, height=label_h_mm * MM_PT)
        w_pt = label_w_mm * MM_PT
        h_pt = label_h_mm * MM_PT

        # закруглённая обводка границы этикетки — ТОЛЬКО для предпросмотра
        # (в PDF и на печати рамки быть не должно)
        if draw_border:
            try:
                radius = min(w_pt, h_pt) * 0.08
                r = max(radius, 1.5)
                x0, y0 = 0.2, 0.2
                x1, y1 = w_pt - 0.2, h_pt - 0.2
                k = 0.5523  # коэф. Безье для четверти окружности

                def _l(p0, p1):
                    page.draw_line(p0, p1, color=(0.55, 0.55, 0.55), width=0.4)

                def _arc(c, p0, p1):
                    # дуга Безье четверти окружности с центром c от p0 до p1
                    ax, ay = p0[0] - c[0], p0[1] - c[1]
                    bx, by = p1[0] - c[0], p1[1] - c[1]
                    c1 = (p0[0] - ax * k, p0[1] - ay * k)
                    c2 = (p1[0] - bx * k, p1[1] - by * k)
                    page.draw_bezier(p0, c1, c2, p1,
                                     color=(0.55, 0.55, 0.55), width=0.4,
                                     fill=None, closePath=False)

                # четыре прямые стороны между скруглениями
                _l((x0 + r, y0), (x1 - r, y0))   # верх
                _l((x1, y0 + r), (x1, y1 - r))   # право
                _l((x1 - r, y1), (x0 + r, y1))   # низ
                _l((x0, y1 - r), (x0, y0 + r))   # лево
                # четыре скруглённых угла (четверти окружностей)
                _arc((x0, y0), (x0 + r, y0), (x0, y0 + r))          # верх.лев
                _arc((x1, y0), (x1 - r, y0), (x1, y0 + r))          # верх.прав
                _arc((x1, y1), (x1 - r, y1), (x1, y1 - r))          # низ.прав
                _arc((x0, y1), (x0 + r, y1), (x0, y1 - r))          # низ.лев
            except Exception:
                pass

        # шрифт с кириллицей
        fontfile = ""
        bold_font = "helv"
        use_font = "helv"
        for candidate in (r"C:/Windows/Fonts/arial.ttf", r"C:/Windows/Fonts/times.ttf"):
            if os.path.exists(candidate):
                fontfile = candidate
                break
        if os.path.exists(r"C:/Windows/Fonts/arialbd.ttf"):
            arialbd = r"C:/Windows/Fonts/arialbd.ttf"
        else:
            arialbd = ""
        if fontfile:
            page.insert_font(fontname="F0", fontfile=fontfile)
            use_font = "F0"
        if arialbd:
            try:
                page.insert_font(fontname="F1", fontfile=arialbd)
                bold_font = "F1"
            except Exception:
                bold_font = use_font

        metric = None
        if fontfile:
            metric = pymupdf.Font(fontfile=fontfile)

        def _tw(text, fs):
            if metric is not None:
                return metric.text_length(text, fontsize=fs)
            return pymupdf.get_text_length(text, fontname="helv", fontsize=fs)

        margin = 3
        box_w = max(w_pt - 2 * margin, 8)

        # --- собираем элементы сверху вниз ---
        image_rect = None
        code_h = 0
        gtin_norm = gtin.strip().replace(" ", "")
        if gtin and show_barcode:
            if gtin_norm and len(gtin_norm) == 13 and gtin_norm.isdigit():
                with tempfile.TemporaryDirectory() as td:
                    png_path = Path(td) / "ean.png"
                    try:
                        proc = subprocess.run(
                            [str(zint_exe), "-b", "EANX", "--scale=6",
                             "-d", gtin_norm, "-o", str(png_path)],
                            capture_output=True, text=True, timeout=15,
                            creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
                        )
                    except subprocess.TimeoutExpired:
                        proc = None
                    if proc is not None and proc.returncode == 0 and png_path.exists():
                        try:
                            png_bytes = png_path.read_bytes()
                        except OSError:
                            png_bytes = None
                        # читаем размеры через PIL (уже в зависимостях)
                        import io as _io
                        from PIL import Image as _PIL
                        try:
                            with _PIL.open(_io.BytesIO(png_bytes)) as _p:
                                _w, _h = _p.size
                        except Exception:
                            _w = _h = 1
                        aspect = _w / _h if _h else 1
                        code_w = int(box_w * 0.72)
                        code_h = int(code_w / aspect)
                        image_rect = (png_bytes, code_w, code_h)

        # текстовые строки (сверху вниз)
        # (текст, размер, шрифт, продолжение предыдущей строки)
        # продолжение = перенос одного поля на вторую строку: такие строки
        # ставятся плотнее, чем отдельные поля
        rows: list[tuple[str, float, str, bool]] = []
        # заголовок (наименование категории) — сверху, жирный
        def _row_font(plain_bold: bool) -> str:
            return bold_font if (arialbd and plain_bold) else use_font

        MIN_FS = 4.5  # ниже этого размера буквы на термоэтикетке не пропечатываются

        def _fit_fs(texts, up_to: float, floor: float = MIN_FS):
            """Наибольший размер шрифта, при котором строки влезают в ширину,
            но не меньше читаемого минимума (floor)."""
            fs = up_to
            while fs > floor:
                if all(_tw(t, fs) <= box_w for t in texts):
                    return fs
                fs -= 0.25
            return max(floor, min(up_to, fs))

        def _add_field(text: str, requested: float | None, bold: bool) -> None:
            """Добавляет строку поля, не уменьшая шрифт ниже читаемого.

            Если строка не влезает по ширине, она НЕ ужимается до нечитаемого
            размера, а разбивается на две строки: подпись и значение
            (например «Дата производства:» и «12.05.2027»)."""
            if not text:
                return
            fname = _row_font(bold)
            limit = requested or 6.0
            if _tw(text, limit) <= box_w:
                rows.append((text, limit, fname, False))
                return
            fs = _fit_fs([text], limit)
            if _tw(text, fs) <= box_w:
                rows.append((text, fs, fname, False))
                return
            # перенос на подпись и значение: значение — продолжение подписи,
            # поэтому ставится к ней вплотную (см. компоновку ниже)
            if ": " in text:
                cap, val = text.split(": ", 1)
                cap += ":"
                rows.append((cap, _fit_fs([cap], limit), fname, False))
                rows.append((val, _fit_fs([val], limit), fname, True))
            else:
                rows.append((text, fs, fname, False))

        if heading:
            _add_field(heading, None, True)
        if name:
            base_fs = size_name or 6.0
            name_font = _row_font(bool(bold_name))
            for idx, chunk in enumerate(_wrap_text(name, base_fs, _tw, box_w)):
                # вторая и следующие строки наименования — продолжение первой
                rows.append((chunk, _fit_fs([chunk], base_fs), name_font,
                             idx > 0))

        # подписи даты/срока/партии: при нехватке ширины переносятся на две
        # строки, а не уменьшаются до нечитаемого размера
        if production_date:
            _add_field(f"Дата производства: {production_date}",
                       size_date, bool(bold_date))
        if expiry:
            _add_field(f"Годен до: {expiry}", size_expiry, bool(bold_expiry))
        if batch:
            _add_field(f"Партия: {batch}", size_batch, bool(bold_batch))
        if gtin:
            # текстовую строку «GTIN: …» на этикетку не печатаем — остаётся
            # только сам штрих-код
            pass

        # --- вертикальная компоновка с учётом метрик шрифта ---
        def _asc(fs: float) -> float:
            if metric is not None:
                return metric.ascender * fs
            return fs * 0.8

        def _desc(fs: float) -> float:
            if metric is not None:
                return abs(metric.descender) * fs
            return fs * 0.2

        n_rows = len(rows)
        avail_h = max(h_pt - 2 * margin, 4)
        asc0 = _asc(rows[0][1]) if n_rows else 0.0
        desc_last = _desc(rows[-1][1]) if n_rows else 0.0

        def _gaps(line_h: float) -> list[float]:
            """Расстояние от предыдущей базовой линии до текущей.

            Строка-продолжение (второе значение перенесённого поля) ставится
            плотнее: интервал считается по метрикам шрифта (подъём + спуск) с
            небольшим уплотнением, а не как между отдельными полями."""
            out = [0.0]
            for i in range(1, n_rows):
                if rows[i][3]:
                    tight = (_asc(rows[i - 1][1]) + _desc(rows[i][1])) * 0.9
                    out.append(min(line_h, tight))
                else:
                    out.append(line_h)
            return out

        def _total(line_h: float) -> tuple[list[float], float]:
            gaps = _gaps(line_h)
            return gaps, (asc0 + sum(gaps) + desc_last) if n_rows else 0.0

        if image_rect:
            img_data, code_w, code_h = image_rect
            line_h = 8.0
            gaps, all_text_h = _total(line_h)
            top_group = code_h + 4 + all_text_h
            # если содержимое не влезает по высоте — уменьшаем межстрочный интервал
            while top_group > avail_h and line_h > 4.5:
                line_h -= 0.5
                gaps, all_text_h = _total(line_h)
                top_group = code_h + 4 + all_text_h
            start_y = (h_pt - top_group) / 2 if top_group < avail_h else margin
            code_top = start_y
            code_height = min(code_h, h_pt - code_top - all_text_h - 4 - margin)
            code_height = max(code_height, 0)
            if code_height >= 4 and code_w >= 4:
                code_left = (w_pt - code_w) / 2
                page.insert_image(
                    pymupdf.Rect(code_left, code_top, code_left + code_w, code_top + code_height),
                    stream=img_data,
                )
                code_h = code_height
            else:
                code_h = 0
                code_top = margin
            text_top = code_top + code_h + 4
            if text_top + all_text_h > h_pt - margin:
                text_top = max(margin, h_pt - margin - all_text_h)
        else:
            # межстрочный интервал подстраивается под объём информации:
            # мало строк — больше воздуха между ними, много — компактнее
            if n_rows:
                if n_rows <= 2:
                    line_h = min(max(avail_h / (n_rows + 1), 9.0), 18.0)
                else:
                    line_h = min(max(avail_h / n_rows, 6.5), 12.0)
                gaps, total_h = _total(line_h)
                while total_h > avail_h and line_h > 4.5:
                    line_h -= 0.5
                    gaps, total_h = _total(line_h)
            else:
                line_h = 8.0
                gaps, total_h = [], 0.0
            text_top = (h_pt - total_h) / 2

        # y у insert_text — это БАЗОВАЯ линия строки, поэтому добавляем ascent:
        # без этого блок текста визуально уезжает вверх от центра
        y = text_top + asc0
        for i, (txt, fs, fname, _tight) in enumerate(rows):
            if i:
                y += gaps[i]
            tw = _tw(txt, fs)
            x = (w_pt - tw) / 2
            page.insert_text((x, y), txt, fontsize=fs, fontname=fname)
    except Exception as exc:
        return 0, f"Ошибка: {exc}", output_pdf

    # сохранение с копиями с номером вместо перезаписи
    output_pdf.parent.mkdir(parents=True, exist_ok=True)
    save_path = output_pdf
    n = 1
    while save_path.exists():
        save_path = output_pdf.with_stem(f"{output_pdf.stem}_{n}")
        n += 1
    try:
        # субсеттинг шрифтов: иначе в PDF попадает весь шрифт (~1 МБ на файл)
        doc.subset_fonts()
    except Exception:
        pass
    try:
        # сжатие картинки штрихкода: без него PDF раздувается в сотни раз
        doc.save(str(save_path), deflate_images=True, deflate_fonts=True)
    except Exception as exc:
        return 0, f"Не удалось сохранить PDF: {exc}", output_pdf
    return 1, "", save_path


def _wrap_text(text, fs, _tw_func, box_w):
    """Переносит строку по словам, чтобы она влезала в box_w."""
    if _tw_func(text, fs) <= box_w:
        return [text]
    words = text.split(" ")
    lines = []
    cur = ""
    for w in words:
        trial = (cur + " " + w).strip()
        if _tw_func(trial, fs) > box_w and cur:
            lines.append(cur)
            cur = w
        else:
            cur = trial
    if cur:
        lines.append(cur)
    return lines


def choose_printer_windows() -> tuple[str, str]:
    """Показывает стандартный диалог печати Windows: выбор принтера, числа
    копий и кнопка «Свойства» с настройками драйвера.

    Возвращает (имя принтера, текст ошибки). Пустое имя без ошибки значит,
    что пользователь отказался от печати."""
    if os.name != "nt":
        return "", "Печать доступна только в Windows."
    try:
        import ctypes
        from ctypes import wintypes

        class PRINTDLGW(ctypes.Structure):
            _fields_ = [
                ("lStructSize", wintypes.DWORD),
                ("hwndOwner", wintypes.HWND),
                ("hDevMode", wintypes.HGLOBAL),
                ("hDevNames", wintypes.HGLOBAL),
                ("hDC", wintypes.HDC),
                ("Flags", wintypes.DWORD),
                ("nFromPage", wintypes.WORD),
                ("nToPage", wintypes.WORD),
                ("nMinPage", wintypes.WORD),
                ("nMaxPage", wintypes.WORD),
                ("nCopies", wintypes.WORD),
                ("hInstance", wintypes.HINSTANCE),
                ("lCustData", wintypes.LPARAM),
                ("lpfnPrintHook", wintypes.LPVOID),
                ("lpfnSetupHook", wintypes.LPVOID),
                ("lpPrintTemplateName", wintypes.LPCWSTR),
                ("lpSetupTemplateName", wintypes.LPCWSTR),
                ("hPrintTemplate", wintypes.HGLOBAL),
                ("hSetupTemplate", wintypes.HGLOBAL),
            ]

        pd = PRINTDLGW()
        pd.lStructSize = ctypes.sizeof(PRINTDLGW)
        pd.Flags = 0x00000008 | 0x00040000  # PD_NOPAGENUMS | PD_USEDEVMODECOPIESANDCOLLATE
        comdlg32 = ctypes.windll.comdlg32
        comdlg32.PrintDlgW.argtypes = [ctypes.POINTER(PRINTDLGW)]
        comdlg32.PrintDlgW.restype = wintypes.BOOL
        comdlg32.CommDlgExtendedError.restype = wintypes.DWORD
        if not comdlg32.PrintDlgW(ctypes.byref(pd)):
            ext = comdlg32.CommDlgExtendedError()
            if ext:
                return "", f"Диалог печати завершился ошибкой (код {ext})."
            return "", ""  # нажата «Отмена»

        kernel32 = ctypes.windll.kernel32
        # 64-битные handle нельзя отдавать в аргумент по умолчанию (c_int):
        # иначе Python падает с OverflowError «int too long to convert»
        kernel32.GlobalSize.argtypes = [ctypes.c_void_p]
        kernel32.GlobalSize.restype = ctypes.c_size_t
        kernel32.GlobalLock.argtypes = [ctypes.c_void_p]
        kernel32.GlobalLock.restype = ctypes.c_void_p
        kernel32.GlobalUnlock.argtypes = [ctypes.c_void_p]
        kernel32.GlobalUnlock.restype = wintypes.BOOL
        kernel32.GlobalFree.argtypes = [ctypes.c_void_p]
        kernel32.GlobalFree.restype = ctypes.c_void_p
        printer = ""
        try:
            if pd.hDevNames:
                size = kernel32.GlobalSize(pd.hDevNames)
                ptr = kernel32.GlobalLock(pd.hDevNames)
                if ptr:
                    buf = ctypes.string_at(ptr, size)
                    kernel32.GlobalUnlock(pd.hDevNames)
                    # DEVNAMES: три WORD-смещения, затем строки в UTF-16
                    device_off = int.from_bytes(buf[2:4], "little")
                    raw = buf[device_off:]
                    printer = raw.decode("utf-16-le", "ignore").split("\x00", 1)[0]
        finally:
            for handle in (pd.hDevMode, pd.hDevNames):
                if handle:
                    kernel32.GlobalFree(handle)
        return printer, ""
    except Exception as exc:
        return "", f"Не удалось открыть диалог печати: {exc}"


def print_pdf_windows(pdf_path: Path, printer: str | None = None) -> str:
    """Отправляет PDF на печать.

    Если указан printer, печать идёт на выбранный в диалоге принтер через
    команду printto; иначе вызывается штатная печать оболочки Windows.
    Возвращает пустую строку при успехе или текст ошибки."""
    if not pdf_path.is_file():
        return f"PDF-файл не найден: {pdf_path}"
    try:
        if printer:
            import ctypes
            from ctypes import wintypes
            shell32 = ctypes.windll.shell32
            shell32.ShellExecuteW.argtypes = [
                wintypes.HWND, wintypes.LPCWSTR, wintypes.LPCWSTR,
                wintypes.LPCWSTR, wintypes.LPCWSTR, ctypes.c_int]
            shell32.ShellExecuteW.restype = ctypes.c_void_p
            rc = shell32.ShellExecuteW(
                None, "printto", str(pdf_path), f'"{printer}"', None, 0)
            if rc and int(rc) > 32:
                return ""
            # printto не поддержан ассоциацией — откроем обычную печать
        os.startfile(str(pdf_path), "print")  # type: ignore[attr-defined]
        return ""
    except Exception as exc:
        return f"Не удалось запустить печать: {exc}"

def merge_pdfs(paths, target, progress_cb=None, cancel_event=None):
    """Объединяет несколько PDF в один файл, сохраняя порядок файлов.

    Возвращает (страниц, текст ошибок, путь к результату). Битые файлы
    пропускаются, их названия попадают в текст ошибок. При существующем
    файле результат сохраняется под следующим свободным именем.
    """
    import pymupdf

    target = Path(target)
    out = pymupdf.open()
    pages = 0
    problems: list[str] = []
    total = len(paths)
    cancelled = False
    try:
        for index, path in enumerate(paths, start=1):
            if cancel_event is not None and cancel_event.is_set():
                cancelled = True
                break
            path = Path(path)
            try:
                with pymupdf.open(str(path)) as doc:
                    out.insert_pdf(doc)
                    pages += doc.page_count
            except Exception as exc:
                problems.append(f"{path.name}: {exc}")
            if progress_cb is not None:
                progress_cb(index, total)
        if cancelled:
            return 0, "Объединение отменено", None
        if pages == 0:
            return 0, "Не удалось прочитать ни один PDF", None
        target.parent.mkdir(parents=True, exist_ok=True)
        saved = target
        counter = 2
        while saved.exists():
            saved = target.with_name(f"{target.stem} ({counter}){target.suffix}")
            counter += 1
        out.save(str(saved))
        return pages, "; ".join(problems), saved
    finally:
        try:
            out.close()
        except Exception:
            pass

def merge_pdf_pages(items, target, add_bookmarks=True,
                    progress_cb=None, cancel_event=None):
    """Собирает PDF из отдельных страниц с учётом поворота.

    items — список (путь, индекс страницы с нуля, добавочный поворот 0/90/180/270).
    Так можно удалять лишние страницы, менять порядок и поворачивать листы.
    Возвращает (страниц, текст ошибок, путь к результату).
    """
    import pymupdf

    target = Path(target)
    out = pymupdf.open()
    docs: dict[str, object] = {}
    pages = 0
    problems: list[str] = []
    toc: list[list] = []
    last_path: str | None = None
    total = len(items)
    try:
        for number, item in enumerate(items, start=1):
            if cancel_event is not None and cancel_event.is_set():
                return 0, "Объединение отменено", None
            path, index, rotation = item
            path = Path(path)
            key = str(path)
            try:
                doc = docs.get(key)
                if doc is None:
                    doc = pymupdf.open(key)
                    docs[key] = doc
                if index < 0 or index >= doc.page_count:
                    raise ValueError(f"нет страницы {index + 1}")
                out.insert_pdf(doc, from_page=index, to_page=index)
                page = out[-1]
                page.set_rotation((page.rotation + int(rotation)) % 360)
                if add_bookmarks and key != last_path:
                    toc.append([1, path.name, pages + 1])
                    last_path = key
                pages += 1
            except Exception as exc:
                problems.append(f"{path.name}: {exc}")
            if progress_cb is not None:
                progress_cb(number, total)
        if pages == 0:
            return 0, "Не удалось прочитать ни одной страницы", None
        if add_bookmarks and toc:
            out.set_toc(toc)
        target.parent.mkdir(parents=True, exist_ok=True)
        saved = target
        counter = 2
        while saved.exists():
            saved = target.with_name(f"{target.stem} ({counter}){target.suffix}")
            counter += 1
        out.save(str(saved))
        return pages, "; ".join(problems), saved
    finally:
        try:
            out.close()
        except Exception:
            pass
        for doc in docs.values():
            try:
                doc.close()
            except Exception:
                pass
