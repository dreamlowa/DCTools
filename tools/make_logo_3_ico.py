#!/usr/bin/env python3
"""Собирает icons/dc-tools-3.ico из icons/dc-tools-3-256.png.

Запуск: python tools\\make_logo_3_ico.py
Требует Pillow.
"""

from pathlib import Path

from PIL import Image

ROOT = Path(__file__).resolve().parent.parent
SRC = ROOT / "icons" / "dc-tools-3-256.png"
OUT = ROOT / "icons" / "dc-tools-3.ico"
SIZES = [(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)]


def main() -> int:
    if not SRC.is_file():
        raise SystemExit(f"Нет исходника: {SRC}")
    image = Image.open(SRC).convert("RGBA")
    image.save(OUT, format="ICO", sizes=SIZES)
    print(f"OK: {OUT} размеры={SIZES}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
