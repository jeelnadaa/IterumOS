# SPDX-License-Identifier: GPL-3.0-or-later
"""Every script can be read. The tests in virtual machines run rarely, and one of them was broken for a day unnoticed."""
import ast
import unittest
from pathlib import Path

ROOT = Path(__file__).parents[1]


class Scripts(unittest.TestCase):
    def test_every_script_can_be_read(self):
        all = [f for folder in ("tests", "tools", "brand", "boot", "image") for f in (ROOT / folder).rglob("*.py")]
        self.assertGreater(len(all), 40)
        for f in all:
            with self.subTest(f.relative_to(ROOT)):
                ast.parse(f.read_text(encoding="utf-8"), str(f))


if __name__ == "__main__":
    unittest.main()
