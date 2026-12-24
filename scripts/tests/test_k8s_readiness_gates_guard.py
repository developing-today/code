import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from k8s_readiness_gates_guard import ReadinessGateError, controller_rbac_ok, diagnose

GATE = "example.com/ready"


def pod(conditions, gates=(GATE,)):
    return {
        "spec": {"readinessGates": [{"conditionType": g} for g in gates]},
        "status": {"conditions": conditions},
    }


class ReadinessGateTests(unittest.TestCase):
    def test_absent_gate_blocks_rollout(self):
        got = diagnose(
            pod(
                [
                    {"type": "ContainersReady", "status": "True"},
                    {
                        "type": "Ready",
                        "status": "False",
                        "reason": "ReadinessGatesNotReady",
                    },
                ]
            )
        )
        self.assertEqual(got["missing_gates"], [GATE])
        self.assertIn("readiness-gate-condition-absent", got["findings"])
        self.assertIn("rollout-blocked-by-readiness-gate", got["findings"])

    def test_false_gate_is_pending_not_missing(self):
        got = diagnose(
            pod(
                [
                    {"type": "ContainersReady", "status": "True"},
                    {"type": GATE, "status": "False"},
                    {
                        "type": "Ready",
                        "status": "False",
                        "reason": "ReadinessGatesNotReady",
                    },
                ]
            )
        )
        self.assertEqual(got["pending_gates"], [GATE])
        self.assertEqual(got["missing_gates"], [])
        self.assertIn("readiness-gate-not-ready", got["findings"])

    def test_all_gates_true_clean(self):
        got = diagnose(
            pod(
                [
                    {"type": "ContainersReady", "status": "True"},
                    {"type": GATE, "status": "True"},
                    {"type": "Ready", "status": "True"},
                ]
            )
        )
        self.assertEqual(got["findings"], [])

    def test_blocked_not_by_gate(self):
        got = diagnose(
            pod(
                [
                    {"type": "ContainersReady", "status": "True"},
                    {"type": GATE, "status": "True"},
                    {
                        "type": "Ready",
                        "status": "False",
                        "reason": "ContainersNotReady",
                    },
                ]
            )
        )
        self.assertIn("rollout-blocked-not-by-gate", got["findings"])
        self.assertNotIn("rollout-blocked-by-readiness-gate", got["findings"])

    def test_stale_condition_and_inconsistent_reason(self):
        got = diagnose(
            pod(
                [
                    {"type": "ContainersReady", "status": "True"},
                    {"type": GATE, "status": "True"},
                    {"type": "old.example.com/gate", "status": "False"},
                    {
                        "type": "Ready",
                        "status": "False",
                        "reason": "ReadinessGatesNotReady",
                    },
                ]
            )
        )
        self.assertIn("readiness-gate-stale-condition", got["findings"])
        self.assertIn("readiness-gate-reason-inconsistent", got["findings"])

    def test_ready_true_despite_pending_gate(self):
        got = diagnose(
            pod(
                [{"type": GATE, "status": "False"}, {"type": "Ready", "status": "True"}]
            )
        )
        self.assertIn("ready-true-despite-pending-gate", got["findings"])

    def test_controller_rbac_needs_status_subresource(self):
        self.assertFalse(
            controller_rbac_ok([{"resources": ["pods"], "verbs": ["update", "patch"]}])
        )
        self.assertFalse(
            controller_rbac_ok([{"resources": ["pods/status"], "verbs": ["get"]}])
        )
        self.assertTrue(
            controller_rbac_ok([{"resources": ["pods/status"], "verbs": ["patch"]}])
        )

    def test_bad_pod_type(self):
        with self.assertRaises(ReadinessGateError):
            diagnose("nope")
        self.assertEqual(diagnose({})["findings"], [])


if __name__ == "__main__":
    unittest.main()
