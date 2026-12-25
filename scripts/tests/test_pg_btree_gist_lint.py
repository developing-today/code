"""btree_gist migration lint tests (#25954)."""

import importlib.util
import sys
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "pg_btree_gist_lint.py"
spec = importlib.util.spec_from_file_location("pg_btree_gist_lint", SCRIPT)
mod = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = mod
spec.loader.exec_module(mod)
E = mod.ExcludeElement
C = mod.ExcludeConstraint


def good(**kw):
    base = dict(
        name="bookings_no_overlap",
        elements=[E("room_id", "bigint", "="), E("during", "tstzrange", "&&")],
        btree_gist_installed=True,
    )
    base.update(kw)
    return C(**base)


class PgBtreeGistLintTest(unittest.TestCase):
    def test_sound_migration_clean(self):
        sql = (
            "CREATE EXTENSION IF NOT EXISTS btree_gist;"
            "ALTER TABLE bookings ADD CONSTRAINT no_overlap "
            "EXCLUDE USING gist (room_id WITH =, during WITH &&);"
        )
        self.assertEqual(mod.lint_migration(sql), [])

    def test_deprecated_inet_opclass_flagged(self):
        sql = "CREATE INDEX i ON nets USING gist (addr gist_inet_ops);"
        findings = mod.lint_migration(sql)
        self.assertTrue(any("gist_inet_ops" in f for f in findings))

    def test_deprecated_cidr_opclass_flagged(self):
        sql = "CREATE INDEX i ON nets USING gist (net gist_cidr_ops);"
        self.assertTrue(any("gist_cidr_ops" in f for f in mod.lint_migration(sql)))

    def test_comment_mention_not_creation(self):
        sql = "-- gist_inet_ops indexes were dropped in 2025\nSELECT 1;"
        self.assertEqual(mod.lint_migration(sql), [])

    def test_exclude_without_extension_flagged(self):
        sql = (
            "ALTER TABLE b ADD CONSTRAINT c EXCLUDE USING gist "
            "(room_id WITH =, during WITH &&);"
        )
        self.assertTrue(any("btree_gist" in f for f in mod.lint_migration(sql)))

    def test_sound_constraint_passes(self):
        self.assertEqual(mod.validate_exclude_constraint(good()), [])

    def test_scalar_equality_needs_btree_gist(self):
        findings = mod.validate_exclude_constraint(good(btree_gist_installed=False))
        self.assertTrue(any("btree_gist" in f for f in findings))

    def test_equality_on_range_and_missing_overlap(self):
        bad = good(
            elements=[E("room_id", "bigint", "="), E("during", "tstzrange", "=")]
        )
        findings = mod.validate_exclude_constraint(bad)
        self.assertTrue(any("does not" in f for f in findings))
        self.assertTrue(any("no overlap" in f for f in findings))


if __name__ == "__main__":
    unittest.main()
