# SPDX-License-Identifier: GPL-3.0-or-later
"""The bar and the lock screen run with an environment of their own (ui/src/alone.rs). A program that inherited it
would see no folders on the network, and no screen reader could read it."""
import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


class CleanChildren(unittest.TestCase):
    def test_programs_are_started_without_what_is_only_ours(self):
        for folder in ("shell/src", "apps/lock/src"):
            for f in sorted((ROOT / folder).rglob("*.rs")):
                # Tests of a file may start what they like.
                code = f.read_text(encoding="utf-8").split("#[cfg(test)]")[0]
                with self.subTest(f.name):
                    self.assertEqual(re.findall(r"(?<!alone::)\bCommand::new\(", code), [], "use iterum_ui::alone::command")
                    self.assertNotIn("app_launch_context()", code, "use iterum_ui::alone::launch_context")

    def test_both_begin_with_it(self):
        for f in ("shell/src/main.rs", "apps/lock/src/main.rs"):
            main = (ROOT / f).read_text(encoding="utf-8").split("fn main()")[1].split("\n}\n")[0]
            self.assertIn("iterum_ui::alone::start();", main.split("gtk::")[0], f)


if __name__ == "__main__":
    unittest.main()
