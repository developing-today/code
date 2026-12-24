import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from otel_metricstransform_lint import lint_config


def cfg(ops, **transform):
    base = {"metric_name": "http.requests", "operations": ops}
    base.update(transform)
    return {"processors": {"metricstransform": {"transforms": [base]}}}


AGG = [{"action": "aggregate_labels", "label_set": ["route"]}]


class MetricTransformLintTest(unittest.TestCase):
    def test_aggregate_ok_in_agent(self):
        self.assertTrue(lint_config(cfg(AGG), role="agent")["ok"])

    def test_aggregate_flagged_in_multi_node_gateway(self):
        result = lint_config(cfg(AGG), role="gateway", replicas=3,
                             multi_node_streams=True)
        self.assertFalse(result["ok"])
        self.assertTrue(any("under-counts" in f
                            for f in result["findings"]))

    def test_aggregate_ok_in_single_gateway(self):
        self.assertTrue(lint_config(cfg(AGG), role="gateway",
                                    replicas=1)["ok"])

    def test_combine_flagged_in_gateway(self):
        result = lint_config(
            cfg([{"action": "combine"}], submatch="http\\..*"),
            role="gateway", multi_node_streams=True)
        self.assertFalse(result["ok"])

    def test_rename_update_safe_anywhere(self):
        ops = [{"action": "rename"}, {"action": "update"},
               {"action": "filter"}]
        self.assertTrue(lint_config(cfg(ops), role="gateway", replicas=5,
                                    multi_node_streams=True)["ok"])

    def test_aggregate_labels_without_label_set_flagged(self):
        result = lint_config(cfg([{"action": "aggregate_labels"}]))
        self.assertFalse(result["ok"])

    def test_combine_without_submatch_flagged(self):
        self.assertFalse(lint_config(cfg([{"action": "combine"}]))["ok"])

    def test_unknown_action_and_role_flagged(self):
        self.assertFalse(lint_config(cfg([{"action": "explode"}]))["ok"])
        self.assertFalse(lint_config(cfg(AGG), role="sidecar")["ok"])


if __name__ == "__main__":
    unittest.main()
