import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from otel_tailsampling_lint import (FEATURE_GATE, audit_decision_wait,
                                    audit_pipeline)


class TailSamplingTests(unittest.TestCase):
    def test_context_processor_before_tail_ok(self):
        self.assertEqual(
            audit_pipeline(["k8sattributes", "tail_sampling", "batch"]), [])

    def test_context_processor_after_tail_flagged(self):
        findings = audit_pipeline(["tail_sampling", "k8sattributes"])
        self.assertTrue(any("k8sattributes" in f for f in findings))

    def test_named_instances_recognized(self):
        self.assertTrue(audit_pipeline(
            ["tail_sampling/main", "k8sattributes/cluster"]))

    def test_tail_storage_needs_feature_gate(self):
        self.assertTrue(audit_pipeline(["tail_sampling"],
                                       {"tail_storage": "file"}))
        self.assertEqual(
            audit_pipeline(["tail_sampling"],
                           {"tail_storage": "file",
                            "feature_gates": [FEATURE_GATE]}), [])

    def test_replicas_need_trace_id_routing(self):
        self.assertTrue(audit_pipeline(["tail_sampling"],
                                       {"replicas": 3}))
        self.assertEqual(
            audit_pipeline(["tail_sampling"],
                           {"replicas": 3,
                            "exporters": ["loadbalancing"]}), [])

    def test_single_replica_no_routing_needed(self):
        self.assertEqual(audit_pipeline(["tail_sampling"],
                                        {"replicas": 1}), [])

    def test_duplicate_tail_sampling_flagged(self):
        self.assertTrue(audit_pipeline(["tail_sampling", "tail_sampling"]))

    def test_decision_wait_bounds(self):
        self.assertEqual(audit_decision_wait(30), [])
        self.assertTrue(audit_decision_wait(0))
        self.assertTrue(audit_decision_wait(3600))
        self.assertTrue(audit_decision_wait("30s"))


if __name__ == "__main__":
    unittest.main()
