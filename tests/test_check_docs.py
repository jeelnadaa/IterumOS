# SPDX-License-Identifier: GPL-3.0-or-later
"""Proves the document check really catches mistakes. Run: python -m unittest discover tests"""
import shutil
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "tools"))
import check_docs  # noqa: E402


class CheckDocs(unittest.TestCase):
    def setUp(self):
        self.dir = Path(tempfile.mkdtemp()) / "copy"
        self.addCleanup(shutil.rmtree, self.dir.parent)
        # Documents link to files all over the project, so everything is copied.
        skip = shutil.ignore_patterns(".git", "node_modules", ".wrangler", "target", "out", "__pycache__", "theme", "*.iso", "*.qcow2")
        shutil.copytree(ROOT, self.dir, ignore=skip)
        self.addCleanup(setattr, check_docs, "ROOT", check_docs.ROOT)
        check_docs.ROOT = self.dir

    def change(self, name, old, new):
        path = self.dir / name
        text = path.read_text(encoding="utf-8")
        self.assertIn(old, text)
        path.write_text(text.replace(old, new, 1), encoding="utf-8")

    def assertProblem(self, words):
        self.assertTrue(any(words in e for e in check_docs.check()), check_docs.check())

    def test_real_documents_agree(self):
        self.assertEqual(check_docs.check(), [])

    def test_renamed_task(self):
        self.change("SPEC.md", "| 1.3 | Compositor |", "| 1.3 | Window manager |")
        self.assertProblem("task 1.3 differs")

    def test_removed_task(self):
        self.change("PROGRESS.md", "| 4.2 | Updates and rollback |", "| 4x | Updates and rollback |")
        self.assertProblem("task 4.2 differs")

    def test_renamed_phase(self):
        self.change("PROGRESS.md", "### Phase 2: Desktop", "### Phase 2: Shell")
        self.assertProblem("phases differ")

    def test_unknown_status(self):
        self.change("PROGRESS.md", "| 5.6 | Version 1.0 | Not started |", "| 5.6 | Version 1.0 | Nearly |")
        self.assertProblem("unknown status")

    def test_wrong_done_count(self):
        self.change("PROGRESS.md", "| 5.6 | Version 1.0 | Not started |", "| 5.6 | Version 1.0 | Done |")
        self.assertProblem("README.md: should say")

    def test_broken_link(self):
        self.change("README.md", "(SPEC.md)", "(MISSING.md)")
        self.assertProblem("broken link MISSING.md")

    def test_broken_heading_link(self):
        self.change("SPEC.md", "(#16-phases)", "(#16-milestones)")
        self.assertProblem("no heading")


if __name__ == "__main__":
    unittest.main()
