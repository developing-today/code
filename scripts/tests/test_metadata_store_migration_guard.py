import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from metadata_store_migration_guard import evaluate


class T(unittest.TestCase):
    def test_current_clean(self):
        self.assertEqual(evaluate({"schema_version": 3}, 3), [])

    def test_no_version(self):
        self.assertTrue(any("no schema_version" in f for f in evaluate({}, 3)))

    def test_future_not_refused(self):
        self.assertTrue(
            any("not refused" in f for f in evaluate({"schema_version": 9}, 3))
        )

    def test_future_refused_ok(self):
        s = {"schema_version": 9, "future_version_refused": True}
        self.assertEqual(evaluate(s, 3), [])

    def test_migration_no_backup(self):
        s = {"schema_version": 2, "migration_rollback": True}
        self.assertTrue(any("no backup" in f for f in evaluate(s, 3)))

    def test_migration_no_rollback(self):
        s = {"schema_version": 2, "migration_backup": True}
        self.assertTrue(any("no rollback" in f for f in evaluate(s, 3)))

    def test_migration_safe(self):
        s = {"schema_version": 2, "migration_backup": True, "migration_rollback": True}
        self.assertEqual(evaluate(s, 3), [])

    def test_downgrade_and_prior(self):
        s = {
            "schema_version": 3,
            "downgrade_attempted": True,
            "prior_version_readable": False,
        }
        f = evaluate(s, 3)
        self.assertTrue(any("downgrade" in x for x in f))
        self.assertTrue(any("prior schema" in x for x in f))


if __name__ == "__main__":
    unittest.main()
