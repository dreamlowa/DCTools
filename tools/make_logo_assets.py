#!/usr/bin/env python3
"""Генерирует PNG/ICO-ассеты логотипа DC Tools из DC-Tools-logo-grid.svg.

Запуск: python tools\\make_logo_assets.py
Требует pymupdf (PyMuPDF) и Pillow — обе есть в dev-окружении проекта.
Создаёт в корне репозитория:
  logo.png            — 256x256 RGBA (используется в шапке и диалогах)
  centrdelfin.ico     — многоразмерный ICO (иконка окна, инсталлятор)
"""
import sys
from pathlib import Path

import pymupdf
from PIL import Image

ROOT = Path(__file__).resolve().parent.parent
SVG = ROOT / "DC-Tools-logo-grid.svg"
OUT_PNG = ROOT / "logo.png"
OUT_ICO = ROOT / "centrdelfin.ico"


def render_png(size: int) -> Image.Image:
    """Рендерит SVG-логотип в RGBA-изображение указанного размера."""
    doc = pymupdf.open(str(SVG))
    if doc.page_count == 0:
        raise RuntimeError("SVG пустой")
    pix = doc[0].get_pixmap(
        matrix=pymupdf.Matrix(size / 1024, size / 1024), alpha=True
    )
    return Image.frombytes("RGBA", (pix.width, pix.height), pix.samples)


def main() -> int:
    if not SVG.is_file():
        print(f"Нет исходника: {SVG}", file=sys.stderr)
        return 1
    img256 = render_png(256)
    img256.save(OUT_PNG, "PNG")
    sizes = [(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)]
    frames = [render_png(w) for w, _ in sizes]
    frames[0].save(
        OUT_ICO,
        format="ICO",
        sizes=sizes,
        append_images=frames[1:],
    )
    corner = img256.getpixel((0, 0))
    print(f"OK: {OUT_PNG} {img256.size} mode={img256.mode} угол={corner}")
    print(f"OK: {OUT_ICO} размеры={sizes}")
    return 0


if __name__ == "__main__":
    sys.exit(main())