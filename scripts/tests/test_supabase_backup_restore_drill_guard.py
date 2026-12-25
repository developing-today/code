import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from supabase_backup_restore_drill_guard import RestoreDrill, validate


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([RestoreDrill("backups")]), [])

    def test_stale_drill(self):
        self.assertTrue(validate([RestoreDrill("backups", drill_age_days=90)]))

    def test_not_isolated(self):
        self.assertTrue(validate([RestoreDrill("backups", isolated_target=False)]))

    def test_checksum(self):
        self.assertTrue(validate([RestoreDrill("backups", checksum_mismatches=2)]))

    def test_zero_objects(self):
        self.assertTrue(validate([RestoreDrill("backups", objects_verified=0)]))

    def test_rpo(self):
        self.assertTrue(
            validate([RestoreDrill("backups", newest_snapshot_age_hours=72)])
        )

    def test_failed(self):
        self.assertTrue(validate([RestoreDrill("backups", drill_succeeded=False)]))

    def test_negative(self):
        self.assertTrue(validate([RestoreDrill("backups", drill_age_days=-1)]))


if __name__ == "__main__":
    unittest.main()
