"""dropdb contract tests (#27448). Oracle: PG dropdb docs."""

import importlib.util
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "pg_dropdb_contract.py"
spec = importlib.util.spec_from_file_location("pg_dropdb_contract", SCRIPT)
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)


class DropdbTest(unittest.TestCase):
    def test_maintenance_db_fallback(self):
        spec_ = mod.parse_dropdb(["app"])
        self.assertEqual(mod.resolve_maintenance_db(spec_)[0], "postgres")
        self.assertEqual(
            mod.resolve_maintenance_db(spec_, postgres_exists=False)[0], "template1"
        )
        # Dropping postgres itself falls back to template1.
        spec_ = mod.parse_dropdb(["postgres"])
        self.assertEqual(mod.resolve_maintenance_db(spec_)[0], "template1")

    def test_explicit_maintenance_db_and_target_rejection(self):
        spec_ = mod.parse_dropdb(["--maintenance-db=admin", "app"])
        self.assertEqual(mod.resolve_maintenance_db(spec_)[0], "admin")
        spec_ = mod.parse_dropdb(["--maintenance-db=app", "app"])
        with self.assertRaises(ValueError):
            mod.resolve_maintenance_db(spec_)

    def test_connection_string_overrides_cli_flags(self):
        spec_ = mod.parse_dropdb(
            [
                "-h",
                "cli-host",
                "-p",
                "5432",
                "--maintenance-db=host=cs-host port=6432 dbname=admin",
                "app",
            ]
        )
        dbname, overrides = mod.resolve_maintenance_db(spec_)
        self.assertEqual(dbname, "admin")
        self.assertEqual(overrides["host"], "cs-host")
        self.assertEqual(overrides["port"], "6432")

    def test_if_exists_and_force_rendering(self):
        self.assertEqual(
            mod.render_sql(mod.parse_dropdb(["app"])), 'DROP DATABASE "app";'
        )
        self.assertEqual(
            mod.render_sql(mod.parse_dropdb(["--if-exists", "--force", "app"])),
            'DROP DATABASE IF EXISTS "app" WITH (FORCE);',
        )

    def test_non_interactive_invariants(self):
        with self.assertRaises(ValueError):
            mod.parse_dropdb(["-i", "-w", "app"])
        with self.assertRaises(ValueError):
            mod.parse_dropdb(["-i", "app"], automation=True)
        spec_ = mod.parse_dropdb(["-W", "-w", "app"])
        self.assertTrue(spec_["no_password"])

    def test_template_and_shape_rejections(self):
        for argv in (
            ["template1"],
            ["template0"],
            [],
            ["a", "b"],
            ["--bogus", "a"],
            ["-p", "99999", "a"],
        ):
            with self.assertRaises(ValueError, msg=str(argv)):
                mod.parse_dropdb(argv)


if __name__ == "__main__":
    unittest.main()
