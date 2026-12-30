# SPDX-License-Identifier: GPL-3.0-or-later
"""Generates every IterumOS logo SVG in this folder from one set of shapes.

Run:  python build_logo.py
The lettering is drawn here from lines and arcs, so no font is used or needed.
"""
from pathlib import Path

HERE = Path(__file__).resolve().parent
INK, PAPER = "#15171C", "#F4F6F9"
AMBER, AMBER_DEEP = "#F2B01E", "#C27A00"  # deep step is for light backgrounds


def mark(fg, accent):
    """Repeat sign on a 64 grid: thick bar, thin bar, a dot, and the dot again, changed."""
    return (
        f'<rect x="8" y="8" width="14" height="48" rx="2.5" fill="{fg}"/>'
        f'<rect x="28" y="8" width="6" height="48" rx="2" fill="{fg}"/>'
        f'<circle cx="49" cy="20.5" r="7.5" fill="{fg}"/>'
        f'<rect x="42" y="36.5" width="14" height="14" rx="2.5" fill="{accent}"/>'
    )


def mark_small(fg, accent):
    """Pixel-snapped 16 grid redraw for favicons and tray icons."""
    return (
        f'<rect x="1" y="1" width="4" height="14" fill="{fg}"/>'
        f'<rect x="6" y="1" width="2" height="14" fill="{fg}"/>'
        f'<circle cx="12" cy="5" r="2.1" fill="{fg}"/>'
        f'<rect x="10" y="9" width="4" height="4" fill="{accent}"/>'
    )


# Letters: (path, left edge, right edge) of the stroke centre line, baseline y=0.
THICK, THIN = 7.0, 4.2
LETTERS = [
    ("M0,-42 V0", 0, 0, THICK),                                                          # I
    ("M0,-39 V-11 A7.5,7.5 0 0 0 7.5,-3.5 H12 M-7,-26.5 H12", -4, 10, THICK),            # t
    ("M-11.5,-14.2 H11.5 A11.5,11.7 0 1 0 8.6,-7.2", -11.5, 11.5, THICK),                # e
    ("M0,-30 V0 M0,-14 A12.5,12.5 0 0 1 12.5,-26.5 H14", 0, 11, THICK),                  # r
    ("M0,-30 V-14 A10.5,10.5 0 0 0 21,-14 V-30 M21,-30 V0", 0, 21, THICK),               # u
    ("M0,-30 V0 M0,-17 A9.25,9.5 0 0 1 18.5,-17 V0 M18.5,-17 A9.25,9.5 0 0 1 37,-17 V0", 0, 37, THICK),  # m
    ("M-18,-21 A18,18.9 0 1 1 18,-21 A18,18.9 0 1 1 -18,-21 Z", -18, 18, THIN),          # O
    ("M11.5,-32 C9.8,-37 5.5,-39.9 0,-39.9 C-7,-39.9 -12,-36 -12,-30.6 C-12,-24.2 -6,-22.6 0,-21.2 "
     "C6.6,-19.7 13,-17.8 13,-11.3 C13,-5.6 7.6,-2.1 0,-2.1 C-6.6,-2.1 -11.6,-5.2 -13.2,-10.8", -12.5, 13, THIN),  # S
]
GAPS = [12, 10.5, 12, 9.5, 14.5, 14, 11.5]


def wordmark(fg, x, baseline):
    out, pen = [], x + THICK / 2
    for i, (d, left, right, w) in enumerate(LETTERS):
        out.append(f'<path transform="translate({pen - left:.2f} {baseline})" d="{d}" stroke-width="{w}"/>')
        pen += (right - left) + (GAPS[i] if i < len(GAPS) else 0)
    width = pen + THIN / 2 - x
    return f'<g fill="none" stroke="{fg}">{"".join(out)}</g>', width


def svg(name, w, h, body, title="IterumOS"):
    (HERE / name).write_text(
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w:g} {h:g}" role="img" '
        f'aria-label="{title}"><title>{title}</title>{body}</svg>\n', encoding="utf-8")


def main():
    variants = {
        "on-light": (INK, AMBER_DEEP), "on-dark": (PAPER, AMBER),
        "mono-black": ("#000000", "#000000"), "mono-white": ("#FFFFFF", "#FFFFFF"),
    }
    for v, (fg, ac) in variants.items():
        svg(f"mark-{v}.svg", 64, 64, mark(fg, ac))
        word, w = wordmark(fg, 74, 53)
        svg(f"logo-{v}.svg", round(74 + w + 8), 64, mark(fg, ac) + word)
        word, w = wordmark(fg, 8, 50)
        svg(f"wordmark-{v}.svg", round(w + 16), 58, word)
    tile = f'<rect width="96" height="96" rx="22" fill="{INK}"/><g transform="translate(12.8 12.8) scale(1.1)">{mark(PAPER, AMBER)}</g>'
    svg("app-icon.svg", 96, 96, tile)
    svg("favicon.svg", 16, 16, f'<rect width="16" height="16" fill="{INK}"/>' + mark_small(PAPER, AMBER))
    svg("symbolic.svg", 16, 16, mark_small("currentColor", "currentColor"))
    svg("start-button-on-dark.svg", 16, 16, mark_small(PAPER, AMBER))
    svg("start-button-on-light.svg", 16, 16, mark_small(INK, AMBER_DEEP))


if __name__ == "__main__":
    main()
