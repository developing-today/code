import copy
import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import one_queue_model_guard as guard


class OneQueueModelGuardTest(unittest.TestCase):
    def plan(self):
        return copy.deepcopy(guard.GOOD_PLAN)

    def test_good_plan_clean(self):
        self.assertEqual(guard.evaluate(self.plan()), [])

    def test_single_queue(self):
        p = self.plan()
        p["single_queue"] = False
        self.assertTrue(guard.evaluate(p))

    def test_priority_order_pull(self):
        p = self.plan()
        p["priority_order_pull"] = False
        self.assertTrue(guard.evaluate(p))

    def test_claim_time_filters_composable(self):
        p = self.plan()
        p["claim_time_filters_composable"] = False
        self.assertTrue(guard.evaluate(p))

    def test_claimer_identity_stamped(self):
        p = self.plan()
        p["claimer_identity_stamped"] = False
        self.assertTrue(guard.evaluate(p))

    def test_claimer_identity_default_filter(self):
        p = self.plan()
        p["claimer_identity_default_filter"] = True
        self.assertTrue(guard.evaluate(p))

    def test_task_requires_enforced_pick_byid_transfer(self):
        p = self.plan()
        p["task_requires_enforced_pick_byid_transfer"] = False
        self.assertTrue(guard.evaluate(p))

    def test_claimer_requirements_enforced(self):
        p = self.plan()
        p["claimer_requirements_enforced"] = False
        self.assertTrue(guard.evaluate(p))


if __name__ == "__main__":
    unittest.main()
