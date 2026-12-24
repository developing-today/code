import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import unittest
from egress_admission_guard import admission_decision, audit_controls

BASE = {"monthly_budget_gb": 1000, "provider_hard_wall_gb": 1100, "egress_used_gb": 100}


class T(unittest.TestCase):
    def test_admit(self):
        self.assertTrue(admission_decision(dict(BASE))["admit_bulk"])

    def test_bulk_hold(self):
        d = admission_decision({**BASE, "egress_used_gb": 850})
        self.assertFalse(d["admit_bulk"])
        self.assertFalse(d["pause_deferrable"])

    def test_pause_95(self):
        d = admission_decision({**BASE, "egress_used_gb": 950})
        self.assertTrue(d["pause_deferrable"])

    def test_hard_wall_inflight(self):
        d = admission_decision(
            {**BASE, "egress_used_gb": 1000, "inflight_gb": 60, "lag_gb": 50}
        )
        self.assertTrue(any("hard wall" in r for r in d["reasons"]))

    def test_stale_fails_closed(self):
        d = admission_decision({"metrics_stale": True})
        self.assertFalse(d["admit_bulk"])

    def test_degraded(self):
        d = admission_decision({**BASE, "link_degraded": True})
        self.assertFalse(d["admit_bulk"])

    def test_override_needs_reason(self):
        d = admission_decision(
            {**BASE, "egress_used_gb": 990, "operator_override": True}
        )
        self.assertFalse(d["admit_bulk"])

    def test_controls(self):
        good = {
            "separate_ingress_egress_meters": True,
            "preserved_classes": [
                "health",
                "security",
                "control-plane",
                "interactive-recovery",
                "sole-backup",
            ],
            "idempotent_pause_resume": True,
            "degraded_link_plan": "fallback priorities",
        }
        self.assertEqual(audit_controls(good), [])
        bad = dict(good, automatic_deletion=True)
        self.assertTrue(any("deletion" in f for f in audit_controls(bad)))


if __name__ == "__main__":
    unittest.main()
