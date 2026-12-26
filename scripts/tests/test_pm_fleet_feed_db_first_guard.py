import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from pm_fleet_feed_db_first_guard import evaluate

OK = {
    "snapshot_landing": "db-rows-first",
    "served_json_source": "derived-from-db",
    "served_shape_changed": False,
    "flipped": True,
    "p0_backup_legs_verified": True,
    "p1_schema_vetted": True,
    "db_path_verified": True,
    "flip_reversible": True,
    "file_pipeline_retired": True,
    "dashboard_changed_without_files": False,
}


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(evaluate(OK), [])

    def test_pre_flip_ok(self):
        self.assertEqual(
            evaluate(dict(OK, flipped=False, file_pipeline_retired=False)), []
        )

    def test_not_db_first(self):
        self.assertIn(
            "snapshot-not-db-first", evaluate(dict(OK, snapshot_landing="file-first"))
        )

    def test_served_not_derived(self):
        self.assertIn(
            "served-json-not-derived",
            evaluate(dict(OK, served_json_source="transported-file")),
        )

    def test_shape_changed(self):
        self.assertIn(
            "served-shape-changed", evaluate(dict(OK, served_shape_changed=True))
        )

    def test_flip_preconditions(self):
        self.assertIn(
            "flip-without-p0-backup-legs",
            evaluate(dict(OK, p0_backup_legs_verified=False)),
        )
        self.assertIn(
            "flip-without-p1-schema-vetted", evaluate(dict(OK, p1_schema_vetted=False))
        )

    def test_flip_unverified_irreversible(self):
        self.assertIn(
            "flip-before-db-path-verified", evaluate(dict(OK, db_path_verified=False))
        )
        self.assertIn("flip-not-reversible", evaluate(dict(OK, flip_reversible=False)))

    def test_retired_early_and_dashboard(self):
        self.assertIn(
            "file-pipeline-retired-early",
            evaluate(dict(OK, flipped=False, db_path_verified=False)),
        )
        self.assertIn(
            "dashboard-depends-on-transported-files",
            evaluate(dict(OK, dashboard_changed_without_files=True)),
        )


if __name__ == "__main__":
    unittest.main()
