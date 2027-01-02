"""Tests for roc_package_modules.py."""

import re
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

    def test_shared_consumer_manifests_list_their_witnesses(self):
        # A top-level expect in an unlisted file can silently miss roc test.
        for manifest in sorted(guard.ROOT.glob("packages/*/tests/package.roc")):
            with self.subTest(package=manifest.parent.parent.name):
                tests = manifest.parent
                header = guard.HEADER.search(manifest.read_text(encoding="utf-8"))
                self.assertIsNotNone(header)
                listed = {name.strip() for name in header.group(1).split(",") if name.strip()}
                witnesses = {
                    path.stem for path in tests.glob("*.roc")
                    if re.search(r"^expect\b", path.read_text(encoding="utf-8"), re.MULTILINE)
                }
                self.assertEqual(sorted(witnesses - listed), [])

    def test_shared_consumers_run_in_roc_test(self):
        runner = (guard.ROOT / "scripts/roc-test.sh").read_text(encoding="utf-8")
        commands = runner.splitlines()
        for package in (
            "id-app-kit", "id-app-primitives", "id-audio-mml", "id-calendar-recurrence",
            "id-codec", "id-color", "id-directional-input", "id-economy", "id-encoding",
            "id-foundation", "id-graph", "id-hash", "id-issue-board-api", "id-json",
            "id-layout", "id-live", "id-pathfinding", "id-productivity-api", "id-qotd-api",
            "id-replay-overlay", "id-rng", "id-runtime", "id-scene", "id-schedule",
            "id-semver", "id-sim-sdk", "id-social", "id-social-api", "id-spatial",
            "id-sync", "id-text-tools", "id-transclude", "id-ui", "id-utility-kit",
            "id-vault-api", "id-workspace-pages-api",
        ):
            with self.subTest(package=package):
                tests = Path("packages") / package / "tests"
                self.assertTrue((guard.ROOT / tests / "package.roc").is_file())
                consumer = (guard.ROOT / tests / "Consumer.roc").read_text(encoding="utf-8")
                self.assertRegex(consumer, r"(?m)^expect\b")
                self.assertEqual(commands.count(f"roc test {tests.as_posix()}/package.roc"), 1)

    def test_the_repository_has_no_uncompiled_modules(self):
        self.assertEqual(guard.orphans(guard.ROOT), [])


if __name__ == "__main__":
    unittest.main()
