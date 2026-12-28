import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from turso_mesh_rotation_guard import RotationRun, cohort_for, validate


def run(**kw):
    base = dict(run_id="r1")
    base.update(kw)
    return RotationRun(**base)


class T(unittest.TestCase):
    def test_sound_run(self):
        self.assertEqual(validate([run()]), [])

    def test_runtime_enumeration(self):
        self.assertTrue(validate([run(db_list_enumerated_at_runtime=False)]))
        self.assertTrue(validate([run(hard_coded_db_list=True)]))

    def test_fourteen_cohorts(self):
        self.assertTrue(validate([run(cohort_count=7)]))
        self.assertTrue(validate([run(cohort_assignment_stable=False)]))

    def test_cohort_hash_stable_bounded(self):
        for name in ("db-a", "db-b", "fleet-queue", "x"):
            self.assertEqual(cohort_for(name), cohort_for(name))
            self.assertTrue(0 <= cohort_for(name) < 14)

    def test_stream_zstd_deltas(self):
        self.assertTrue(validate([run(snapshot_format="full-dump")]))

    def test_failure_retry_named(self):
        self.assertTrue(validate([run(failed_export_in_retry_list=False)]))
        self.assertTrue(validate([run(failed_export_named=False)]))
        self.assertTrue(validate([run(cohort_miss_silent=True)]))

    def test_last_success_tracked(self):
        self.assertTrue(validate([run(last_success_tracked_per_db=False)]))

    def test_registry_and_secrets(self):
        self.assertTrue(validate([run(schedule_registry_row=False)]))
        self.assertTrue(validate([run(secrets_by_name_only=False)]))


if __name__ == "__main__":
    unittest.main()
