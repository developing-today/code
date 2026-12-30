import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from tmpdir_cleaner_exclusion_guard import CleanerRun, validate


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([CleanerRun("tmp-clean")]), [])

    def test_missing_exclusion(self):
        self.assertTrue(validate([CleanerRun("tmp-clean", excluded_roots=1)]))

    def test_stale_exclusions(self):
        self.assertTrue(validate([CleanerRun("tmp-clean", exclusion_age_hours=48)]))

    def test_no_manifest(self):
        self.assertTrue(validate([CleanerRun("tmp-clean", dry_run_manifest=False)]))

    def test_outside_allowlist(self):
        self.assertTrue(
            validate([CleanerRun("tmp-clean", deletions_outside_allowlist=1)])
        )

    def test_short_age(self):
        self.assertTrue(validate([CleanerRun("tmp-clean", age_threshold_hours=1)]))

    def test_inside_git(self):
        self.assertTrue(validate([CleanerRun("tmp-clean", deleted_inside_git=1)]))

    def test_negative(self):
        self.assertTrue(validate([CleanerRun("tmp-clean", live_roots=-1)]))


if __name__ == "__main__":
    unittest.main()
