import pathlib, sys, unittest

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[1]))
from pg_deferrable_unique_lint import (
    audit_migration,
    find_unique_constraints,
    find_on_conflict_targets,
)


class T(unittest.TestCase):
    def test_find_constraints(self):
        cs = find_unique_constraints(
            "ALTER TABLE t ADD CONSTRAINT u UNIQUE (email) DEFERRABLE"
        )
        self.assertTrue(cs[0]["deferrable"])
        self.assertEqual(cs[0]["columns"], ["email"])

    def test_unique_index_not_deferrable(self):
        cs = find_unique_constraints("CREATE UNIQUE INDEX u ON t (email)")
        self.assertFalse(cs[0]["deferrable"])

    def test_targets(self):
        self.assertEqual(
            find_on_conflict_targets(
                "INSERT INTO t VALUES (1) ON CONFLICT (email) DO NOTHING"
            ),
            [["email"]],
        )

    def test_sound_upsert(self):
        sql = (
            "CREATE UNIQUE INDEX u ON t (email); INSERT INTO t "
            "VALUES (1) ON CONFLICT (email) DO NOTHING;"
        )
        self.assertEqual(audit_migration(sql), [])

    def test_deferrable_arbiter_flagged(self):
        sql = (
            "ALTER TABLE t ADD UNIQUE (email) DEFERRABLE; "
            "INSERT INTO t VALUES (1) ON CONFLICT (email) DO NOTHING;"
        )
        f = audit_migration(sql, reason="swap")
        self.assertTrue(any("arbiter" in x for x in f))

    def test_deferrable_no_reason(self):
        f = audit_migration("ALTER TABLE t ADD UNIQUE (email) DEFERRABLE")
        self.assertTrue(any("no stated reason" in x for x in f))

    def test_deferrable_with_reason_ok(self):
        self.assertEqual(
            audit_migration(
                "ALTER TABLE t ADD UNIQUE (email) DEFERRABLE",
                reason="in-transaction email swaps",
            ),
            [],
        )

    def test_named_constraint_arbiter(self):
        sql = (
            "ALTER TABLE t ADD CONSTRAINT uq UNIQUE (email) "
            "DEFERRABLE INITIALLY DEFERRED; INSERT INTO t VALUES (1) "
            "ON CONFLICT ON CONSTRAINT uq DO NOTHING;"
        )
        f = audit_migration(sql, reason="swap")
        self.assertTrue(any("uq" in x for x in f))


if __name__ == "__main__":
    unittest.main()
