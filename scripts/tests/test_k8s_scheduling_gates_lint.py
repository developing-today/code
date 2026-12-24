import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from k8s_scheduling_gates_lint import (LintError, audit_alert,
                                       audit_gate_mutation, audit_pod,
                                       validate_gate_name)


class SchedulingGatesTests(unittest.TestCase):
    def test_qualified_name_ok(self):
        self.assertEqual(validate_gate_name("example.com/hold"),
                         "example.com/hold")

    def test_unqualified_rejected(self):
        for bad in ("hold", "example/hold", "a/b/c", ""):
            with self.assertRaises(LintError, msg=bad):
                validate_gate_name(bad)

    def test_bad_segments_rejected(self):
        for bad in ("example.com/", "example.com/-x",
                    "example.com/" + "x" * 64, "-example.com/hold"):
            with self.assertRaises(LintError, msg=bad):
                validate_gate_name(bad)

    def test_audit_pod_clean_and_dupes(self):
        spec = {"schedulingGates": [{"name": "example.com/a"},
                                     {"name": "example.com/b"}]}
        self.assertEqual(audit_pod(spec), [])
        spec["schedulingGates"].append({"name": "example.com/a"})
        self.assertTrue(any("duplicate" in f for f in audit_pod(spec)))

    def test_audit_pod_unnamed(self):
        self.assertTrue(audit_pod({"schedulingGates": [{}]}))
        self.assertEqual(audit_pod({}), [])

    def test_removal_only_mutation(self):
        old = [{"name": "example.com/a"}, {"name": "example.com/b"}]
        self.assertEqual(audit_gate_mutation(old, old[:1]), [])
        self.assertEqual(audit_gate_mutation(old, []), [])

    def test_readdition_flagged(self):
        old = [{"name": "example.com/a"}]
        new = [{"name": "example.com/a"}, {"name": "example.com/b"}]
        findings = audit_gate_mutation(old, new)
        self.assertEqual(len(findings), 1)
        self.assertIn("example.com/b", findings[0])

    def test_alert_distinguishes_gated(self):
        self.assertEqual(
            audit_alert('scheduler_pending_pods{queue!="gated"} > 0'), [])
        self.assertEqual(
            audit_alert('scheduler_pending_pods{queue="gated"} > 0'), [])
        self.assertTrue(audit_alert("scheduler_pending_pods > 0"))
        self.assertEqual(audit_alert("up == 0"), [])


if __name__ == "__main__":
    unittest.main()
