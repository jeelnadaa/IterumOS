# SPDX-License-Identifier: GPL-3.0-or-later
"""A setting that no program reads is a promise nobody keeps. Nine of them stood in Settings until January 2027, because
each had a name, a help text and a place, and every test about settings passed."""
import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def code(*tops):
    """Everything that runs, without its tests."""
    return {f: f.read_text(encoding="utf-8").split("#[cfg(test)]")[0] for top in tops for f in (ROOT / top).rglob("*.rs") if "target" not in f.parts}


class SettingsAreUsed(unittest.TestCase):
    def test_every_setting_is_read_by_somebody(self):
        settings = []
        for f, t in code("core/components/src").items():
            for m in re.finditer(r"#\[derive\([^)]*\bComponent\b[^)]*\)\](.*?)\n\}", t, re.S):
                name = re.search(r"pub struct (\w+)", m.group(1))
                settings += [(name.group(1), s) for s in re.findall(r"^    pub (\w+):", m.group(1), re.M)] if name else []
        self.assertGreater(len(settings), 300)
        # Comparing the old with the new one only says that something changed.
        lines = [line for t in code("compositor", "shell", "apps", "ui", "core").values() for line in t.splitlines() if not re.search(r"old\.[\w.]+ !=", line)]
        text = "\n".join(lines)
        unused = [f"{part}.{s}" for part, s in settings if not re.search(rf"\.{s}\b", text)]
        self.assertEqual(unused, [], "these settings do nothing")


if __name__ == "__main__":
    unittest.main()
