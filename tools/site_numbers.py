# SPDX-License-Identifier: GPL-3.0-or-later
"""Puts the numbers of docs/hyprland.md on the website. site/tests/test_site.py says when they differ.

  python tools/site_numbers.py            writes them
  python tools/site_numbers.py --check    only says whether they are right
"""
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
PAGE = ROOT / "site/public/index.html"


def main():
    n = re.search(r"Of (\d+) options, \*\*(\d+) are the same here, (\d+) work in another way, (\d+) aren't needed, and (\d+) are missing", (ROOT / "docs/hyprland.md").read_text(encoding="utf-8")).groups()
    old = PAGE.read_bytes().decode("utf-8")
    new, count = re.subn(r"Of \d+ Hyprland options, \d+ are the same(.*?)\d+ work another way(.*?)\d+ aren’t needed(.*?)\d+ are missing",
                         lambda m: f"Of {n[0]} Hyprland options, {n[1]} are the same{m[1]}{n[2]} work another way{m[2]}{n[3]} aren’t needed{m[3]}{n[4]} are missing", old, flags=re.S)
    if count != 1:
        sys.exit("The sentence about Hyprland isn't on the page any more, or differs.")
    if "--check" in sys.argv:
        sys.exit(0 if new == old else "The website has old numbers about Hyprland: python tools/site_numbers.py")
    if new != old:
        PAGE.write_bytes(new.encode("utf-8"))


if __name__ == "__main__":
    main()
