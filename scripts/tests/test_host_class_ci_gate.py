import sys, unittest
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from host_class_ci_gate import GateError, evaluate_gate

EVIDENCE = {"capacity_profile": "selected", "cost_basis": "measured"}
RUN = {"host_class": "server-a", "qualified": True, "workload": "w",
       "metric": "p95_ms", "percentile": 95, "samples": 30,
       "value": 90.0, "threshold": 100.0}

class T(unittest.TestCase):
    def test_pass_on_qualified_same_class(self):
        v = evaluate_gate(EVIDENCE, RUN,
                          {"host_class": "server-a", "workload": "w"})
        self.assertEqual(v["verdict"], "pass")
    def test_threshold_before_evidence_refused(self):
        with self.assertRaises(GateError):
            evaluate_gate({"capacity_profile": "unselected",
                           "cost_basis": "unmeasured"}, RUN)
    def test_incomplete_evidence_not_gated(self):
        v = evaluate_gate({"capacity_profile": "selected",
                           "cost_basis": "unmeasured"},
                          {**RUN, "threshold": None})
        self.assertEqual(v["verdict"], "not_gated")
    def test_unqualified_host_fails_visibly(self):
        v = evaluate_gate(EVIDENCE, {**RUN, "qualified": False})
        self.assertEqual(v["verdict"], "fail")
        self.assertEqual(v["reason"], "unqualified_host")
    def test_baseline_class_mismatch_fails(self):
        v = evaluate_gate(EVIDENCE, RUN,
                          {"host_class": "generic-4core",
                           "workload": "w"})
        self.assertEqual(v["reason"], "baseline_class_mismatch")
    def test_regression_fails(self):
        v = evaluate_gate(EVIDENCE, {**RUN, "value": 101.0})
        self.assertEqual(v["reason"], "regression")
    def test_missing_measurement_never_passes(self):
        v = evaluate_gate(EVIDENCE, {**RUN, "value": None})
        self.assertEqual(v["verdict"], "fail")
        v = evaluate_gate(EVIDENCE, {**RUN, "samples": 0})
        self.assertEqual(v["reason"], "no_samples")
    def test_absent_evidence_state_raises(self):
        with self.assertRaises(GateError):
            evaluate_gate({}, RUN)

if __name__ == "__main__":
    unittest.main()
