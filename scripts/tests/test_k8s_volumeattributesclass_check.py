import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from k8s_volumeattributesclass_check import check_pvc  # noqa: E402


def pvc(**kw):
    base = {
        "name": "data-0",
        "spec_class": "gold",
        "current_class": "gold",
        "modify_status": None,
        "diverging_seconds": 0,
    }
    base.update(kw)
    return base


def codes(r):
    return {a["code"] for a in r["alerts"]}


class TestVAC(unittest.TestCase):
    def test_converged_quiet(self):
        r = check_pvc(pvc())
        self.assertTrue(r["converged"])
        self.assertEqual(r["alerts"], [])

    def test_infeasible_alerts(self):
        r = check_pvc(pvc(current_class="silver", modify_status="Infeasible"))
        self.assertIn("modify-infeasible", codes(r))

    def test_divergence_without_status_alerts(self):
        r = check_pvc(pvc(current_class="silver"))
        self.assertIn("divergence-without-status", codes(r))

    def test_in_progress_within_budget_quiet(self):
        r = check_pvc(
            pvc(
                current_class="silver",
                modify_status="InProgress",
                diverging_seconds=300,
            )
        )
        self.assertEqual(r["alerts"], [])
        self.assertFalse(r["converged"])

    def test_over_budget_alerts(self):
        r = check_pvc(
            pvc(current_class="silver", modify_status="Pending", diverging_seconds=7200)
        )
        self.assertIn("modify-over-budget", codes(r))

    def test_unknown_status_flagged(self):
        r = check_pvc(pvc(current_class="silver", modify_status="Done"))
        self.assertIn("unknown-modify-status", codes(r))

    def test_stale_status_when_converged(self):
        r = check_pvc(pvc(modify_status="InProgress"))
        self.assertIn("stale-modify-status", codes(r))

    def test_custom_budget(self):
        r = check_pvc(
            pvc(
                current_class="silver",
                modify_status="InProgress",
                diverging_seconds=300,
            ),
            budget_seconds=60,
        )
        self.assertIn("modify-over-budget", codes(r))


if __name__ == "__main__":
    unittest.main()
