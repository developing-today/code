"""Tests for roc_app_host_shape.py."""

import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import roc_app_host_shape as shape

WEB = """app [program] {
    pf: platform "../../../examples/roc-web-wasm/platform.roc",
    game: "../game/main.roc",
}

import game.Game

# Thin host.
Model : Game.State

program = Game.program
"""


class HostShape(unittest.TestCase):
    def tree(self, files):
        root = Path(tempfile.mkdtemp())
        for rel, text in files.items():
            path = root / rel
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(text, encoding="utf-8")
        return root

    def test_the_standard_hosts_pass(self):
        program = WEB.replace(
            "roc-web-wasm/platform.roc", "roc-world/platform-pure.roc"
        ).replace("Game.program", "Game.program_pure")
        core = WEB.replace("game", "core").replace("Game", "App")
        root = self.tree(
            {
                "apps/demo/app.toml": "",
                "apps/demo/web/main.roc": core,
                "apps/demo/program/main.roc": program,
            }
        )
        self.assertEqual(shape.violations(root), [])
        self.assertEqual(shape.main(["--root", str(root)]), 0)

    def test_extra_code_a_wrong_platform_or_a_mismatched_package_fails(self):
        root = self.tree(
            {
                "apps/demo/app.toml": "",
                "apps/demo/web/main.roc": WEB + "\nextra = 1\n",
                "apps/demo/program/main.roc": WEB,
                "apps/other/app.toml": "",
                "apps/other/web/main.roc": WEB.replace("Game", "App"),
                "apps/other/program/main.roc": WEB.replace(
                    "roc-web-wasm/platform.roc", "roc-world/platform-pure.roc"
                ),
            }
        )
        found = dict(shape.violations(root))
        self.assertIn("four-line host", found["apps/demo/web/main.roc"])
        self.assertIn("roc-web-wasm/platform.roc", found["apps/demo/program/main.roc"])
        self.assertIn("game.App", found["apps/other/web/main.roc"])
        self.assertIn("program_pure", found["apps/other/program/main.roc"])
        self.assertEqual(shape.main(["--root", str(root)]), 1)

    def test_a_directory_without_a_manifest_is_skipped(self):
        root = self.tree({"apps/kernel/web/main.roc": "anything\n"})
        self.assertEqual(shape.violations(root), [])

    def test_the_repository_passes(self):
        self.assertEqual(shape.violations(shape.ROOT), [])


if __name__ == "__main__":
    unittest.main()
