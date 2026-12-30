# SPDX-License-Identifier: GPL-3.0-or-later
"""Draws the IterumOS wallpapers. Everything is made here, so there is no other source or licence.

Run:  python brand/build_wallpapers.py [FOLDER]

The picture is the logo's idea, very large and out of focus: a thick bar, a thin
bar, a circle, and the same shape again as an amber square.
"""
import sys
from pathlib import Path

from PIL import Image, ImageChops, ImageDraw, ImageFilter

W, H = 3840, 2160
LOOKS = {
    # name: (top colour, bottom colour, bars, circle, square, light)
    "default": ("#0E1216", "#1D242A", "#2B343B", "#3A454D", "#F2B01E", 0.34),
    "light": ("#F7FAFC", "#DDE5EA", "#FFFFFF", "#F1F5F7", "#F2B01E", 0.55),
}


def rgb(value):
    return tuple(int(value[i:i + 2], 16) for i in (1, 3, 5))


def gradient(top, bottom):
    mask = Image.linear_gradient("L").resize((W, H), Image.BICUBIC).rotate(0)
    return Image.composite(Image.new("RGB", (W, H), rgb(bottom)), Image.new("RGB", (W, H), rgb(top)), mask)


def soft(draw, blur, strength):
    small = Image.new("L", (W // 4, H // 4), 0)
    draw(ImageDraw.Draw(small), 0.25)
    return small.filter(ImageFilter.GaussianBlur(blur / 4)).resize((W, H), Image.BICUBIC).point(lambda v: int(v * strength))


def build(name, out):
    top, bottom, bar, circle, square, light = LOOKS[name]
    im = gradient(top, bottom)

    def box(x, y, w, h, r):
        return lambda d, k: d.rounded_rectangle([x * k, y * k, (x + w) * k, (y + h) * k], r * k, fill=255)

    base = 1860
    parts = [
        (box(base, -260, 640, 2700, 90), 6, 0.9, bar),
        (box(base + 820, -260, 270, 2700, 70), 6, 0.9, bar),
        (box(base + 1230, 420, 560, 560, 280), 5, 0.95, circle),
    ]
    for shape, blur, strength, color in parts:
        # A shadow first, so the shapes seem to float.
        im = Image.composite(Image.new("RGB", (W, H), tuple(int(c * 0.55) for c in rgb(top))) if name == "default" else Image.new("RGB", (W, H), rgb("#B9C5CC")), im, ImageChops.offset(soft(shape, 110, 0.5), 30, 60))
        im = Image.composite(Image.new("RGB", (W, H), rgb(color)), im, soft(shape, blur, strength))
    glow = soft(box(base + 1230, 1180, 560, 560, 70), 420, light)
    im = Image.composite(Image.new("RGB", (W, H), rgb(square)), im, glow)
    im = Image.composite(Image.new("RGB", (W, H), rgb(square)), im, soft(box(base + 1230, 1180, 560, 560, 70), 5, 1.0))
    # Fine grain hides the steps a smooth gradient shows on 8-bit screens.
    noise = Image.effect_noise((W, H), 5).convert("L")
    im = ImageChops.add(im, Image.merge("RGB", [noise] * 3), scale=1, offset=-128)
    # Gradients need few colours, so a good JPEG looks the same at a tenth of the size.
    out.mkdir(parents=True, exist_ok=True)
    im.save(out / f"{name}.jpg", quality=90, optimize=True)
    return out / f"{name}.jpg"


if __name__ == "__main__":
    for look in LOOKS:
        print(build(look, Path(sys.argv[1] if len(sys.argv) > 1 else Path(__file__).parent / "wallpapers")))
