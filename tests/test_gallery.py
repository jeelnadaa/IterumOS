# SPDX-License-Identifier: GPL-3.0-or-later
"""The list of the gallery fits what lies in it. If it didn't, every PC would refuse the files."""
import subprocess
import sys
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


class Gallery(unittest.TestCase):
    def test_the_list_is_up_to_date(self):
        r = subprocess.run([sys.executable, ROOT / "tools/gallery.py", "--check"], capture_output=True, text=True)
        self.assertEqual(r.returncode, 0, r.stderr)


if __name__ == "__main__":
    unittest.main()
