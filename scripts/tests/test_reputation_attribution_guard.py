import copy
import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import reputation_attribution_guard as guard


class ReputationGuardTest(unittest.TestCase):
    def plan(self):
        return copy.deepcopy(guard.GOOD_PLAN)

    def test_good_plan_clean(self):
        self.assertEqual(guard.evaluate(self.plan()), [])

    def test_unproven_supplier_charge_refused(self):
        p = self.plan()
        p["invalid_signature_charged_only_to_proven_supplier"] = False
        self.assertTrue(any("proven" in f for f in guard.evaluate(p)))

    def test_unattributed_required(self):
        p = self.plan()
        p["unproven_attribution_recorded_unattributed"] = False
        self.assertTrue(any("unattributed" in f for f in guard.evaluate(p)))

    def test_contradiction_not_verdict(self):
        p = self.plan()
        p["contradiction_evidence_treated_as_verdict"] = True
        self.assertTrue(any("verdict" in f for f in guard.evaluate(p)))

    def test_hysteresis_required(self):
        p = self.plan()
        p["hysteresis_prevents_threshold_oscillation"] = False
        self.assertTrue(any("hysteresis" in f for f in guard.evaluate(p)))

    def test_local_only(self):
        p = self.plan()
        p["reputation_effects_local_only"] = False
        self.assertTrue(any("local" in f for f in guard.evaluate(p)))

    def test_evidence_threshold_required(self):
        p = self.plan()
        p["class_change_requires_evidence_threshold"] = False
        self.assertTrue(any("threshold" in f for f in guard.evaluate(p)))

    def test_rollback_never_loosens_gate(self):
        p = self.plan()
        p["rollback_loosens_signature_gate"] = True
        p["rollback_restores_manual_local_policy"] = False
        self.assertEqual(len(guard.evaluate(p)), 2)


if __name__ == "__main__":
    unittest.main()
