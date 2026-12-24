"""createuser contract tests (#27479). Oracle: PG createuser docs."""

import importlib.util
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "pg_createuser_contract.py"
spec = importlib.util.spec_from_file_location("pg_createuser_contract", SCRIPT)
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)


class CreateuserTest(unittest.TestCase):
    def test_least_privilege_defaults(self):
        sql = mod.render_sql(mod.parse_createuser(["alice"]))[0]
        for attr in (
            "LOGIN",
            "NOSUPERUSER",
            "NOCREATEDB",
            "NOCREATEROLE",
            "NOREPLICATION",
            "NOBYPASSRLS",
            "INHERIT",
            "CONNECTION LIMIT -1",
        ):
            self.assertIn(attr, sql)
        self.assertNotIn(" SUPERUSER", sql.replace("NOSUPERUSER", ""))

    def test_explicit_grants_and_last_flag_wins(self):
        spec_ = mod.parse_createuser(["-s", "-S", "-d", "--bypassrls", "bob"])
        self.assertFalse(spec_["superuser"])
        self.assertTrue(spec_["createdb"])
        self.assertTrue(spec_["bypassrls"])

    def test_repeatable_membership_accumulates(self):
        spec_ = mod.parse_createuser(
            [
                "-g",
                "readers",
                "--member-of=writers",
                "-g",
                "readers",
                "-a",
                "admin1",
                "--with-admin=admin2",
                "carol",
            ]
        )
        self.assertEqual(spec_["member_of"], ["readers", "writers"])
        self.assertEqual(spec_["with_admin"], ["admin1", "admin2"])
        sql = mod.render_sql(spec_)
        self.assertIn('IN ROLE "readers", "writers"', sql[0])
        self.assertIn('GRANT "carol" TO "admin1" WITH ADMIN OPTION', sql[1])

    def test_connection_limit_bounds(self):
        self.assertEqual(mod.parse_createuser(["-c", "0", "d"])["connection_limit"], 0)
        self.assertEqual(
            mod.parse_createuser(["--connection-limit=-1", "d"])["connection_limit"], -1
        )
        for bad in ("-2", "2147483648", "many"):
            with self.assertRaises(ValueError):
                mod.parse_createuser(["-c", bad, "d"])

    def test_automation_rejects_interactive_and_missing_user(self):
        with self.assertRaises(ValueError):
            mod.parse_createuser(["--interactive"], automation=True)
        with self.assertRaises(ValueError):
            mod.parse_createuser([])
        with self.assertRaises(ValueError):
            mod.parse_createuser(["a", "b"])
        with self.assertRaises(ValueError):
            mod.parse_createuser(["--frobnicate", "a"])

    def test_username_is_quoted(self):
        sql = mod.render_sql(mod.parse_createuser(['we"ird']))[0]
        self.assertIn('"we""ird"', sql)


if __name__ == "__main__":
    unittest.main()
