# SPDX-License-Identifier: GPL-3.0-or-later
"""Tests the boot theme builder. Run: python -m unittest discover tests"""
import json
import re
import sys
import tempfile
import unittest
from pathlib import Path

from PIL import Image

BOOT = Path(__file__).resolve().parent.parent / "boot"
sys.path.insert(0, str(BOOT))
import build  # noqa: E402


class BuildTheme(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.dir = Path(folder.name)

    def settings(self, **changes):
        s = json.loads((BOOT / "settings.json").read_text(encoding="utf-8"))
        s["wordmark"] = str(BOOT / s["wordmark"])
        s.update(changes)
        path = self.dir / "settings.json"
        path.write_text(json.dumps(s), encoding="utf-8")
        return path

    def build(self, **changes):
        return build.build(self.settings(**changes), self.dir / "theme", "/theme")

    def test_every_picture_the_script_loads_exists(self):
        out = self.build()
        script = (out / "iterum.script").read_text(encoding="utf-8")
        names = set(re.findall(r'Image\("([a-z]+)-"', script))
        self.assertGreaterEqual(len(names), 9)
        for name in names - {"change"}:
            for size in ("1x", "2x"):
                self.assertTrue((out / f"{name}-{size}.png").exists(), f"{name}-{size}")
        steps = int(re.search(r"^STEPS = (\d+);", script, re.M)[1])
        for i in range(steps + 1):
            self.assertTrue((out / f"change-{i}-2x.png").exists())

    def test_settings_reach_the_theme(self):
        out = self.build(accent="#00AA66", background="#000000", speed=2, motion=False)
        with Image.open(out / "change-12-1x.png") as im:
            self.assertEqual(im.getpixel((im.width // 2, im.height // 2)), (0, 0xAA, 0x66, 255))
        script = (out / "iterum.script").read_text(encoding="utf-8")
        for line in ("bg_r = 0.0020;", "speed = 2;", "motion = 0;"):
            self.assertIn(line, script)

    def test_bad_settings_are_refused_with_a_reason(self):
        for changes, words in (
            ({"accent": "orange"}, "accent must be a colour"),
            ({"speed": 0}, "speed must be"),
            ({"speed": True}, "speed must be"),
            ({"motion": "yes"}, "motion must be"),
            ({"colour": "#FFFFFF"}, "Unknown setting: colour"),
            ({"foreground": "#222222"}, "hard to read"),
        ):
            with self.subTest(changes), self.assertRaisesRegex(ValueError, words):
                self.build(**changes)


if __name__ == "__main__":
    unittest.main()
