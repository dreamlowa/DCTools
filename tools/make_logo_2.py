"""Рисует логотип DCTools 2: синий скруглённый квадрат, DataMatrix и цифра 2.

Запуск: python tools/make_logo_2.py
Результат: icons/dc-tools-2-256.png, -64.png, -32.png и dc-tools-2.ico
"""

from __future__ import annotations

import random
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

ROOT = Path(__file__).resolve().parent.parent
ICONS = ROOT / "icons"
BASE = 1024
BLUE = (37, 99, 235, 255)
BLUE_TOP = (59, 130, 246, 255)
WHITE = (255, 255, 255, 255)


def rounded_square(size: int, margin: int, radius: int) -> Image.Image:
    mask = Image.new("L", (size, size), 0)
    draw = ImageDraw.Draw(mask)
    draw.rounded_rectangle(
        (margin, margin, size - margin, size - margin), radius=radius, fill=255
    )
    return mask


def gradient(size: int, top: tuple[int, int, int, int], bottom: tuple[int, int, int, int]) -> Image.Image:
    image = Image.new("RGBA", (size, size))
    pixels = image.load()
    for y in range(size):
        t = y / max(size - 1, 1)
        color = tuple(round(top[i] * (1 - t) + bottom[i] * t) for i in range(3)) + (255,)
        for x in range(size):
            pixels[x, y] = color
    return image


def draw_datamatrix(draw: ImageDraw.ImageDraw, left: int, top: int, modules: int, module: int) -> None:
    """DataMatrix: сплошные левая и нижняя границы, пунктир сверху и справа."""
    rng = random.Random(2026)
    for row in range(modules):
        for col in range(modules):
            solid_edge = col == 0 or row == modules - 1
            timing = (row == 0 and col % 2 == 0) or (col == modules - 1 and row % 2 == 1)
            if solid_edge or timing or rng.random() < 0.45:
                x = left + col * module
                y = top + row * module
                draw.rectangle((x, y, x + module - 1, y + module - 1), fill=WHITE)


def build() -> Image.Image:
    canvas = Image.new("RGBA", (BASE, BASE), (0, 0, 0, 0))
    margin, radius = 64, 200
    mask = rounded_square(BASE, margin, radius)
    canvas.paste(gradient(BASE, BLUE_TOP, BLUE), (0, 0), mask)

    draw = ImageDraw.Draw(canvas)
    modules, module = 17, 30
    grid_left, grid_top = 150, 150
    draw_datamatrix(draw, grid_left, grid_top, modules, module)

    font = ImageFont.truetype(r"C:\Windows\Fonts\segoeuib.ttf", 360)
    text = "2"
    x = BASE - margin - 90
    y = BASE - margin - 70
    draw.text((x, y), text, font=font, fill=WHITE, anchor="rs")
    return canvas


def main() -> None:
    ICONS.mkdir(exist_ok=True)
    image = build()
    for size in (256, 64, 32):
        image.resize((size, size), Image.LANCZOS).save(ICONS / f"dc-tools-2-{size}.png")
    image.resize((256, 256), Image.LANCZOS).save(
        ICONS / "dc-tools-2.ico",
        sizes=[(16, 16), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)],
    )
    print("готово:", ICONS / "dc-tools-2-256.png")


if __name__ == "__main__":
    main()
