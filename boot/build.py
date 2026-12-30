# SPDX-License-Identifier: GPL-3.0-or-later
"""Builds the Plymouth theme from settings.json.

Run:  python boot/build.py [--settings FILE] [--out FOLDER] [--install-dir PATH]
Needs Pillow. Users will change these settings inside IterumOS (SPEC section 5.8).
"""
import argparse
import json
import re
from pathlib import Path

from PIL import Image, ImageDraw

HERE = Path(__file__).resolve().parent
KEYS = {"background", "foreground", "accent", "wordmark", "speed", "motion"}
STEPS = 12  # pictures between circle and square; must match STEPS in iterum.script
SMOOTH = 8  # draw this many times larger, then shrink, for clean edges


def rgb(value):
    return tuple(int(value[i:i + 2], 16) for i in (1, 3, 5))


def luminance(color):
    c = [v / 255 for v in color]
    c = [v / 12.92 if v <= 0.04045 else ((v + 0.055) / 1.055) ** 2.4 for v in c]
    return 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]


def contrast(a, b):
    hi, lo = sorted((luminance(a), luminance(b)), reverse=True)
    return (hi + 0.05) / (lo + 0.05)


def load_settings(path):
    """Reads settings and explains, in plain words, anything that can't be used."""
    s = json.loads(Path(path).read_text(encoding="utf-8"))
    if unknown := s.keys() - KEYS:
        raise ValueError(f"Unknown setting: {', '.join(sorted(unknown))}")
    if missing := KEYS - s.keys():
        raise ValueError(f"Missing setting: {', '.join(sorted(missing))}")
    for key in ("background", "foreground", "accent"):
        if not re.fullmatch(r"#[0-9A-Fa-f]{6}", str(s[key])):
            raise ValueError(f"{key} must be a colour like #15171C, not {s[key]!r}")
    if isinstance(s["speed"], bool) or not isinstance(s["speed"], (int, float)) or not 0.25 <= s["speed"] <= 4:
        raise ValueError("speed must be a number from 0.25 to 4")
    if not isinstance(s["motion"], bool):
        raise ValueError("motion must be true or false")
    ratio = contrast(rgb(s["background"]), rgb(s["foreground"]))
    if ratio < 4.5:
        raise ValueError(f"The password text would be hard to read: contrast is {ratio:.1f}, and it needs 4.5")
    return s


def shape(w, h, radius, color, outline=None):
    """A rounded rectangle, w by h pixels."""
    big = Image.new("RGBA", (round(w * SMOOTH), round(h * SMOOTH)), (*color, 0))
    box = (0, 0, big.width - 1, big.height - 1)
    if outline:
        ImageDraw.Draw(big).rounded_rectangle(box, radius * SMOOTH, outline=(*color, 255), width=round(outline * SMOOTH))
    else:
        ImageDraw.Draw(big).rounded_rectangle(box, radius * SMOOTH, fill=(*color, 255))
    return big.resize((round(w), round(h)), Image.LANCZOS)


def mix(a, b, t):
    return tuple(round(x + (y - x) * t) for x, y in zip(a, b))


def build(settings_path, out, install_dir):
    s = load_settings(settings_path)
    bg, fg, accent = (rgb(s[k]) for k in ("background", "foreground", "accent"))
    mask = Image.open(Path(settings_path).resolve().parent / s["wordmark"]).convert("RGBA").getchannel("A")
    out.mkdir(parents=True, exist_ok=True)

    for name, u in (("1x", 2.5), ("2x", 5)):
        pictures = {
            "thick": shape(14 * u, 48 * u, 2.5 * u, fg),
            "thin": shape(6 * u, 48 * u, 2 * u, fg),
            "circle": shape(15 * u, 15 * u, 7.5 * u, fg),
            "bullet": shape(4 * u, 4 * u, 2 * u, fg),
            "field": shape(130 * u, 16 * u, 4 * u, mix(bg, fg, 0.55), outline=0.6 * u),
            "track": shape(130 * u, 2 * u, u, mix(bg, fg, 0.25)),
            "fill": shape(130 * u, 2 * u, u, accent),
        }
        for i in range(STEPS + 1):
            t = i / STEPS
            side = (15 - t) * u
            pictures[f"change-{i}"] = shape(side, side, (7.5 - 5 * t) * u, mix(fg, accent, t))
        height = round(22 * u)
        word = Image.new("RGBA", (round(mask.width * height / mask.height), height), (*fg, 0))
        word.putalpha(mask.resize(word.size, Image.LANCZOS))
        pictures["word"] = word
        for key, picture in pictures.items():
            picture.save(out / f"{key}-{name}.png", optimize=True)

    # Plymouth rounds colours down, so aim for the middle of each step.
    lines = [f"{p}_{c} = {min((v + 0.5) / 255, 1):.4f};" for p, color in (("bg", bg), ("fg", fg)) for c, v in zip("rgb", color)]
    lines += [f"speed = {s['speed']};", f"motion = {int(s['motion'])};", ""]
    script = "\n".join(lines) + (HERE / "iterum.script").read_text(encoding="utf-8")
    (out / "iterum.script").write_text(script, encoding="utf-8", newline="\n")
    theme = (HERE / "iterum.plymouth").read_text(encoding="utf-8").replace("@DIR@", install_dir)
    (out / "iterum.plymouth").write_text(theme, encoding="utf-8", newline="\n")
    return out


if __name__ == "__main__":
    a = argparse.ArgumentParser(description="Build the IterumOS boot animation")
    a.add_argument("--settings", type=Path, default=HERE / "settings.json")
    a.add_argument("--out", type=Path, default=HERE / "theme")
    a.add_argument("--install-dir", default="/usr/share/plymouth/themes/iterum")
    args = a.parse_args()
    try:
        print("Built", build(args.settings, args.out, args.install_dir))
    except (ValueError, OSError) as error:
        raise SystemExit(f"Boot animation not built. {error}")
