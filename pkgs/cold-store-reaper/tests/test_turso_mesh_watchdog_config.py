"""Oracle: the Nix watchdog interface preserves the shell topology contract.

These source-contract regressions follow the sibling restore-schedule tests;
they check declarations and environment wiring, not a Home Manager deployment.
"""

import itertools
import re
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[3]
MODULE = ROOT / "nixos" / "home" / "laptop-backups.nix"
HOST = ROOT / "nixos" / "hosts" / "default.nix"
WATCHDOG = ROOT / "nixos" / "home" / "laptop-backups-watchdog.sh"
ENUM_LIST_TYPE = (
    r"type = lib\.types\.addCheck\s*\(\s*lib\.types\.listOf\s*\(\s*lib\.types\.enum"
)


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
                self.assertRegex(declaration, ENUM_LIST_TYPE)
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

    def test_enum_list_type_matcher_ignores_parenthesis_whitespace(self):
        # Oracle: whitespace between Nix tokens does not change this type's
        # addCheck -> listOf -> enum structure. Exhaust four inter-token gaps.
        for gaps in itertools.product(("", " ", "\n  ", "\t"), repeat=4):
            declaration = (
                f"type = lib.types.addCheck{gaps[0]}({gaps[1]}"
                f'lib.types.listOf{gaps[2]}({gaps[3]}lib.types.enum ["r2"]))'
                " (values: values != [ ]);"
            )
            with self.subTest(gaps=gaps):
                self.assertRegex(declaration, ENUM_LIST_TYPE)

    def test_enum_list_type_matcher_rejects_semantic_mutations(self):
        # Oracle: deleting/replacing any type constructor is not formatting;
        # the source-contract check must continue rejecting these mutations.
        declaration = (
            'type = lib.types.addCheck (lib.types.listOf (lib.types.enum ["r2"]))'
            " (values: values != [ ]);"
        )
        for old, new in (
            ("lib.types.addCheck", "lib.types.anything"),
            ("lib.types.listOf", "lib.types.attrsOf"),
            ("lib.types.enum", "lib.types.str"),
        ):
            with self.subTest(constructor=old):
                self.assertNotRegex(declaration.replace(old, new), ENUM_LIST_TYPE)

    def test_class_b_run_check_is_independent_and_enabled_on_laptop(self):
        module = MODULE.read_text(encoding="utf-8")
        host = HOST.read_text(encoding="utf-8")
        watchdog = WATCHDOG.read_text(encoding="utf-8")
        self.assertIn(
            '(lib.optional cfg.watchdog.meshClassBEnable "mesh-class-b")', module
        )
        self.assertRegex(
            module,
            r"meshClassBEnable = lib\.mkOption \{\s*type = lib\.types\.bool;\s*default = false;",
        )
        self.assertIn("services.laptop-backups.watchdog.meshClassBEnable = true;", host)
        self.assertIn("if want_job mesh-class-b; then", watchdog)
        self.assertIn("turso-mesh-restic-class-b: run record", watchdog)
        self.assertIn("meshClassBMaxSnapshotAgeHours", module)
        self.assertIn("LAPTOP_BACKUPS_MESH_CLASS_B_MAX_SNAPSHOT_AGE_HOURS", module)
        self.assertIn("class-b-last-success.json", module)
        self.assertIn("oldest_snapshot database=", watchdog)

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
