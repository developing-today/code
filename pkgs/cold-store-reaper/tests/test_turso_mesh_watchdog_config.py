"""Oracle: the Nix watchdog interface preserves the shell topology contract.

These source-contract regressions follow the sibling restore-schedule tests;
they check declarations and environment wiring, not a Home Manager deployment.
"""

import re
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[3]
MODULE = ROOT / "nixos" / "home" / "laptop-backups.nix"
WATCHDOG = ROOT / "nixos" / "home" / "laptop-backups-watchdog.sh"


class MeshWatchdogConfigTests(unittest.TestCase):
    def test_typed_nonempty_options_preserve_complete_shell_topology(self):
        module = MODULE.read_text(encoding="utf-8")
        watchdog = WATCHDOG.read_text(encoding="utf-8")
        for option, variable, expected in (
            (
                "meshLegs",
                "LEGS",
                ["class-a", "class-b", "replicate", "class-d", "class-e", "embeds"],
            ),
            ("meshStores", "STORES", ["r2", "laptop", "drive"]),
        ):
            with self.subTest(option=option):
                block = re.search(
                    rf"      {option} = lib.mkOption \{{(.*?)\n      \}};",
                    module,
                    re.DOTALL,
                )
                self.assertIsNotNone(block, f"missing typed option {option}")
                declaration = block.group(1)
                self.assertRegex(
                    declaration,
                    r"type = lib\.types\.addCheck\s*\(lib\.types\.listOf\s*\(lib\.types\.enum",
                )
                self.assertIn("(values: values != [ ])", declaration)
                enum = re.search(
                    r"lib\.types\.enum\s*\[(.*?)\]", declaration, re.DOTALL
                )
                default = re.search(r"default = \[(.*?)\];", declaration, re.DOTALL)
                self.assertIsNotNone(enum)
                self.assertIsNotNone(default)
                self.assertEqual(re.findall(r'"([^\"]+)"', enum.group(1)), expected)
                self.assertEqual(re.findall(r'"([^\"]+)"', default.group(1)), expected)
                self.assertIn(
                    f'MESH_{variable}="${{LAPTOP_BACKUPS_MESH_{variable}:-{",".join(expected)}}}"',
                    watchdog,
                )

    def test_service_forwards_configured_scope_without_enabling_mesh(self):
        module = MODULE.read_text(encoding="utf-8")
        for option, variable in (("meshLegs", "LEGS"), ("meshStores", "STORES")):
            with self.subTest(option=option):
                self.assertIn(
                    f'"LAPTOP_BACKUPS_MESH_{variable}=${{lib.concatStringsSep "," cfg.watchdog.{option}}}"',
                    module,
                )
        self.assertRegex(
            module,
            r"meshEnable = lib\.mkOption \{\s*type = lib\.types\.bool;\s*default = false;",
        )


if __name__ == "__main__":
    unittest.main()
