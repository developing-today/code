"""Tests for roc_package_modules.py."""

import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import roc_package_modules as guard


class PackageModules(unittest.TestCase):
    def tree(self, files):
        root = Path(tempfile.mkdtemp())
        for rel, text in files.items():
            path = root / rel
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(text, encoding="utf-8")
        return root

    def test_an_unexported_unimported_module_fails(self):
        root = self.tree(
            {
                "packages/id-demo/package.roc": "# demo\npackage [Used] {}\n",
                "packages/id-demo/Used.roc": "Used := {}.{}\n",
                "packages/id-demo/Lost.roc": "Lost := {}.{}\n",
            }
        )
        self.assertEqual(guard.orphans(root), ["packages/id-demo/Lost.roc"])
        self.assertEqual(guard.main(["--root", str(root)]), 1)

    def test_a_retired_module_fails_and_names_its_replacement(self):
        root = self.tree(
            {
                "packages/id-foundation/package.roc": "package [Interval] {}\n",
                "packages/id-foundation/Interval.roc": "Interval := {}.{}\n",
                "packages/id-foundation/Range.roc": "Range := {}.{}\n",
            }
        )
        self.assertEqual(guard.retired(root), [("packages/id-foundation/Range.roc", guard.RETIRED["packages/id-foundation/Range.roc"])])
        self.assertEqual(guard.main(["--root", str(root)]), 1)
        self.assertEqual(guard.main(["--root", str(root), "packages/id-foundation/Interval.roc"]), 0)

    def test_named_files_limit_the_report(self):
        root = self.tree(
            {
                "packages/id-demo/package.roc": "package [Used] {}\n",
                "packages/id-demo/Used.roc": "Used := {}.{}\n",
                "packages/id-demo/Lost.roc": "Lost := {}.{}\n",
            }
        )
        self.assertEqual(
            guard.main(["--root", str(root), "pkgs/id/packages/id-demo/Used.roc"]), 0
        )
        self.assertEqual(
            guard.main(["--root", str(root), "pkgs/id/packages/id-demo/Lost.roc"]), 1
        )

    def test_a_module_imported_by_a_sibling_passes(self):
        root = self.tree(
            {
                "packages/id-demo/package.roc": "package [Used] {}\n",
                "packages/id-demo/Used.roc": "import Helper\nUsed := {}.{}\n",
                "packages/id-demo/Helper.roc": "Helper := {}.{}\n",
            }
        )
        self.assertEqual(guard.orphans(root), [])
        self.assertEqual(guard.main(["--root", str(root)]), 0)

    def test_platform_files_and_tests_are_skipped(self):
        root = self.tree(
            {
                "examples/roc-demo/package.roc": "package [Used] {}\n",
                "examples/roc-demo/Used.roc": "Used := {}.{}\n",
                "examples/roc-demo/platform.roc": '# host\nplatform "demo"\n',
                "examples/roc-demo/tests/Consumer.roc": "app [main] {}\n",
            }
        )
        self.assertEqual(guard.orphans(root), [])

    def test_the_repository_has_no_uncompiled_modules(self):
        self.assertEqual(guard.orphans(guard.ROOT), [])


if __name__ == "__main__":
    unittest.main()
