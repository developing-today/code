import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))

from worker_promotion_gate import (
    PromotionError,
    apply_gate,
    check_manual_retirement,
    decide_promotion,
    drift_census,
)

GOOD = {
    "name": "w",
    "builds_from_main": True,
    "deployed_commit": "abc",
    "merge_commit": "abc",
    "health_ok": True,
    "prior_serving": "old",
}


class WorkerPromotionGateTest(unittest.TestCase):
    def test_clean_gate_promotes(self):
        result = apply_gate(dict(GOOD))
        self.assertTrue(result["promoted"])
        self.assertEqual(result["serving"], "abc")

    def test_pm_worker_out_of_scope(self):
        promote, findings = decide_promotion(dict(GOOD, pm_stack=True))
        self.assertFalse(promote)
        self.assertEqual(findings, ["pm-worker-out-of-scope"])

    def test_commit_mismatch_blocks(self):
        promote, findings = decide_promotion(dict(GOOD, deployed_commit="zzz"))
        self.assertFalse(promote)
        self.assertIn("deployed-commit-mismatch", findings)

    def test_missing_commit_endpoint_named(self):
        _, findings = decide_promotion(dict(GOOD, deployed_commit=None))
        self.assertIn("no-commit-endpoint", findings)

    def test_health_failure_keeps_prior_and_is_visible(self):
        result = apply_gate(dict(GOOD, health_ok=False))
        self.assertFalse(result["promoted"])
        self.assertEqual(result["serving"], "old")
        self.assertEqual(result["failure"], ["health-gate-failed"])

    def test_not_built_from_main_blocks(self):
        _, findings = decide_promotion(dict(GOOD, builds_from_main=False))
        self.assertIn("not-built-from-main", findings)

    def test_manual_retirement_needs_proven_pipeline(self):
        with self.assertRaises(PromotionError):
            check_manual_retirement({"manual_deploy_retired": True})
        self.assertTrue(
            check_manual_retirement(
                {"manual_deploy_retired": True, "pipeline_proven": True}
            )
        )

    def test_drift_census(self):
        workers = [
            dict(GOOD),
            dict(GOOD, name="x", deployed_commit="old"),
            dict(GOOD, name="pm", pm_stack=True, deployed_commit="old"),
        ]
        self.assertEqual(drift_census(workers, "abc"), {"x": "behind-main"})


if __name__ == "__main__":
    unittest.main()
