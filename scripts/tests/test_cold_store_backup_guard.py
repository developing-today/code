import copy
import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import cold_store_backup_guard as guard


class ColdStoreBackupGuardTest(unittest.TestCase):
    def plan(self):
        return copy.deepcopy(guard.GOOD_PLAN)

    def test_good_plan_clean(self):
        self.assertEqual(guard.evaluate(self.plan()), [])

    def test_nightly_run_scheduled(self):
        p = self.plan()
        p["nightly_run_scheduled"] = False
        self.assertTrue(guard.evaluate(p))

    def test_turso_supabase_d1_covered(self):
        p = self.plan()
        p["turso_supabase_d1_covered"] = False
        self.assertTrue(guard.evaluate(p))

    def test_artifacts_content_addressed(self):
        p = self.plan()
        p["artifacts_content_addressed"] = False
        self.assertTrue(guard.evaluate(p))

    def test_size_cap_failure_mode_handled(self):
        p = self.plan()
        p["size_cap_failure_mode_handled"] = False
        self.assertTrue(guard.evaluate(p))

    def test_clean_run_recorded(self):
        p = self.plan()
        p["clean_run_recorded"] = False
        self.assertTrue(guard.evaluate(p))

    def test_restore_claim_without_restore_evidence(self):
        p = self.plan()
        p["restore_claim_without_restore_evidence"] = True
        self.assertTrue(guard.evaluate(p))

    def test_proposed_r2_presented_as_shipped(self):
        p = self.plan()
        p["proposed_r2_presented_as_shipped"] = True
        self.assertTrue(guard.evaluate(p))


if __name__ == "__main__":
    unittest.main()
