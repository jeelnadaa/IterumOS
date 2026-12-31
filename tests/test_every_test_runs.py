# SPDX-License-Identifier: GPL-3.0-or-later
"""A test that nobody runs is worse than none. Each file has to stand in GitHub's check and in tools/check.sh."""
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


class EveryTestRuns(unittest.TestCase):
    def test_every_file_is_named(self):
        files = [p.relative_to(ROOT).as_posix() for d in ("desktop", "ui", "system") for p in sorted((ROOT / "tests" / d).glob("test_*.py"))]
        self.assertGreater(len(files), 8)
        for where in (".github/workflows/checks.yml", "tools/check.sh"):
            text = (ROOT / where).read_text(encoding="utf-8")
            self.assertEqual([f for f in files if f not in text], [], f"not in {where}")


if __name__ == "__main__":
    unittest.main()
