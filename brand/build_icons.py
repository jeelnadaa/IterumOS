# SPDX-License-Identifier: GPL-3.0-or-later
"""Draws the icons of the IterumOS programs, all from the same parts.

Run:  python brand/build_icons.py

Each is a rounded square with one simple drawing, and one amber part, like the
square in the logo. The drawings are our own.
"""
from pathlib import Path

OUT = Path(__file__).resolve().parent.parent / "packages/files/icons"
INK, AMBER = "#F4F6F9", "#F2B01E"
BACK = {"slate": ("#39434B", "#20272C"), "blue": ("#3A6B9C", "#264869"), "green": ("#3B7D62", "#275342"), "plum": ("#6C4F7F", "#483455"), "black": ("#2A3036", "#12161A"), "red": ("#94504A", "#643430")}


def line(d, width=3.4, color=INK, extra=""):
    return f'<path d="{d}" fill="none" stroke="{color}" stroke-width="{width}" stroke-linecap="round" stroke-linejoin="round" {extra}/>'


def rect(x, y, w, h, r, color=INK, extra=""):
    return f'<rect x="{x}" y="{y}" width="{w}" height="{h}" rx="{r}" fill="{color}" {extra}/>'


def dot(x, y, r, color=INK):
    return f'<circle cx="{x}" cy="{y}" r="{r}" fill="{color}"/>'


ICONS = {
    "Settings": ("slate", line("M17 23h30M17 32h30M17 41h30", 3.6, "#8E99A1") + dot(38, 23, 5) + dot(25, 32, 5, AMBER) + dot(41, 41, 5)),
    "Files": ("blue", f'<path d="M14 21a4 4 0 0 1 4-4h8.5l5 5H46a4 4 0 0 1 4 4v2H14z" fill="#BFD4E8"/>' + rect(14, 25, 36, 22, 4) + rect(20, 38, 12, 3.6, 1.8, AMBER)),
    "Terminal": ("black", line("M18 24l8 8-8 8", 4) + rect(30, 38, 15, 4, 2, AMBER)),
    "TaskManager": ("green", rect(17, 34, 6, 13, 2) + rect(27, 26, 6, 21, 2) + rect(37, 17, 6, 30, 2, AMBER)),
    "Store": ("plum", f'<path d="M17 26h30l-2.4 19a3.4 3.4 0 0 1-3.4 3H22.8a3.4 3.4 0 0 1-3.4-3z" fill="{INK}"/>' + line("M24.5 26v-3a7.5 7.5 0 0 1 15 0v3") + rect(27, 32.5, 10, 10, 2.4, AMBER)),
    "Guide": ("blue", f'<path d="M32 20c-4-3-9-4-16-4v28c7 0 12 1 16 4 4-3 9-4 16-4V16c-7 0-12 1-16 4z" fill="{INK}"/>' + line("M32 20v28", 2, "#8FA6BB") + rect(37, 24, 7, 7, 1.8, AMBER)),
    "Welcome": ("slate", rect(18, 17, 8, 30, 2.4) + rect(30, 17, 3.6, 30, 1.6) + dot(42.5, 26, 4.6) + rect(38, 34, 9, 9, 2, AMBER)),
    "Installer": ("green", line("M32 16v18M24.5 27l7.5 7.5 7.5-7.5", 4) + rect(16, 40, 32, 7, 3) + dot(43, 43.5, 1.8, AMBER)),
    "Screenshot": ("red", line("M17 25v-5a3 3 0 0 1 3-3h5M39 17h5a3 3 0 0 1 3 3v5M47 39v5a3 3 0 0 1-3 3h-5M25 47h-5a3 3 0 0 1-3-3v-5") + rect(26, 26, 12, 12, 2.6, AMBER)),
    "Viewer": ("plum", rect(15, 18, 34, 28, 4) + f'<path d="M19 42l9-11 6 7 4-4 7 8z" fill="#7C5F90"/>' + dot(39, 26, 3.4, AMBER)),
    "Editor": ("slate", rect(18, 14, 28, 36, 4) + line("M24 23h16M24 30h16", 2.6, "#8E99A1") + rect(24, 36, 10, 3, 1.5, AMBER)),
}


def build(name, back, inside):
    top, bottom = BACK[back]
    return (f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64" width="64" height="64">'
            f'<!-- Made by brand/build_icons.py. GPL-3.0-or-later -->'
            f'<defs><linearGradient id="g" x1="0" y1="0" x2="0" y2="1"><stop stop-color="{top}"/><stop offset="1" stop-color="{bottom}"/></linearGradient></defs>'
            f'<rect x="4" y="4" width="56" height="56" rx="13" fill="url(#g)"/>'
            f'<rect x="4.5" y="4.5" width="55" height="55" rx="12.5" fill="none" stroke="#fff" stroke-opacity=".12"/>{inside}</svg>\n')


if __name__ == "__main__":
    OUT.mkdir(parents=True, exist_ok=True)
    for name, (back, inside) in ICONS.items():
        (OUT / f"org.iterum.{name}.svg").write_text(build(name, back, inside), encoding="utf-8", newline="\n")
    print(f"{len(ICONS)} icons in {OUT}")
