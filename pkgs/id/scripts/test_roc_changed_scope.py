"""Tests for roc_changed_scope.py."""

import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import roc_changed_scope as scope


class ChangedScope(unittest.TestCase):
    def tree(self):
        root = Path(tempfile.mkdtemp())
        files = {
            "examples/roc-world/package.roc": "package [Line] {}\n",
            "packages/id-base/package.roc": 'package [Base] { lib: "../../examples/roc-world/package.roc" }\n',
            "packages/id-base/tests/package.roc": 'package [Consumer] { base: "../package.roc" }\n',
            "packages/id-kit/package.roc": 'package [Kit] { base: "../id-base/package.roc" }\n',
            "packages/id-kit/tests/package.roc": 'package [Consumer] { kit: "../package.roc" }\n',
            "packages/id-other/package.roc": "package [Other] {}\n",
            "apps/uses-kit/app.toml": "",
            "apps/uses-kit/core/main.roc": 'package [App] { kit: "../../../packages/id-kit/package.roc" }\n',
            "apps/uses-kit/web/main.roc": 'app [program] { core: "../core/main.roc" }\n',
            "apps/plain/app.toml": "",
            "apps/plain/game/main.roc": 'package [Game] { other: "../../../packages/id-other/package.roc" }\n',
            "apps/plain/stdio/main.roc": 'app [program] { game: "../game/main.roc" }\n',
            "apps/kernel/game/main.roc": 'package [Game] { kit: "../../../packages/id-kit/package.roc" }\n',
        }
        for rel, text in files.items():
            path = root / rel
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(text, encoding="utf-8")
        return root

    def test_a_package_change_reaches_its_consumers_transitively(self):
        root = self.tree()
        units = scope.affected(root, ["packages/id-base/Base.roc"])
        self.assertEqual(
            units,
            {
                ("package", "id-base"),
                ("package", "id-kit"),
                ("app", "uses-kit"),
                ("app", "kernel"),
            },
        )
        checks, tests = scope.targets(root, units)
        self.assertEqual(
            checks, ["apps/uses-kit/core/main.roc", "apps/uses-kit/web/main.roc"]
        )
        self.assertEqual(
            tests,
            [
                "apps/uses-kit/core/main.roc",
                "packages/id-base/tests/package.roc",
                "packages/id-kit/tests/package.roc",
            ],
        )

    def test_an_app_change_checks_only_that_app(self):
        root = self.tree()
        checks, tests = scope.targets(
            root, scope.affected(root, ["apps/plain/game/Game.roc"])
        )
        self.assertEqual(
            checks, ["apps/plain/game/main.roc", "apps/plain/stdio/main.roc"]
        )
        self.assertEqual(tests, ["apps/plain/game/main.roc"])

    def test_the_platform_package_reaches_everything_that_imports_it(self):
        root = self.tree()
        units = scope.affected(root, ["examples/roc-world/Line.roc"])
        self.assertIn(("app", "uses-kit"), units)
        self.assertNotIn(("app", "plain"), units)

    def test_a_change_outside_roc_checks_nothing(self):
        root = self.tree()
        self.assertEqual(
            scope.targets(
                root, scope.affected(root, ["crates/id-core/src/lib.rs", "book/x.md"])
            ),
            ([], []),
        )


if __name__ == "__main__":
    unittest.main()
