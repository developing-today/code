"""The migration corpus is the oracle for fleet RLS coverage.

Every fleet-managed table that has ENABLE ROW LEVEL SECURITY must also have
FORCE ROW LEVEL SECURITY in 0029_force_rls.sql, and no unrelated table may be
forced by that migration. This fails on the parent revision and passes when
the migration covers the complete current fleet RLS set.
"""

from pathlib import Path
import re
import unittest


ROOT = Path(__file__).resolve().parents[2]
MIGRATIONS = ROOT / "pkgs/fleet/migrations"
ENABLE = re.compile(
    r"^\s*alter\s+table\s+([a-z_][a-z_0-9]*)\.([a-z_][a-z_0-9]*)"
    r"\s+enable\s+row\s+level\s+security\s*;",
    re.IGNORECASE | re.MULTILINE,
)
FORCE = re.compile(
    r"^\s*alter\s+table\s+([a-z_][a-z_0-9]*)\.([a-z_][a-z_0-9]*)"
    r"\s+force\s+row\s+level\s+security\s*;",
    re.IGNORECASE | re.MULTILINE,
)


class FleetForceRlsMigrationTest(unittest.TestCase):
    def test_force_migration_covers_exactly_the_fleet_rls_tables(self):
        enabled = set()
        for path in MIGRATIONS.glob("*.sql"):
            enabled.update(ENABLE.findall(path.read_text()))

        migration = MIGRATIONS / "0029_force_rls.sql"
        forced = set(FORCE.findall(migration.read_text()))

        self.assertEqual(enabled, forced)
        self.assertEqual(41, len(enabled))

    def test_force_migration_checks_each_table_owner_can_bypass_rls(self):
        migration = (MIGRATIONS / "0029_force_rls.sql").read_text().lower()

        self.assertIn("pg_roles owner", migration)
        self.assertIn("owner.rolsuper or owner.rolbypassrls", migration)
        self.assertIn("would block table-owner access", migration)


if __name__ == "__main__":
    unittest.main()
