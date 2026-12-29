import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from otel_metric_identity_lint import lint_collector_config


def config(processors=None, pipelines=None):
    return {"processors": processors or {}, "service": {"pipelines": pipelines or {}}}


class MetricIdentityLintTest(unittest.TestCase):
    def test_clean_config_ok(self):
        cfg = config(
            {
                "resource": {
                    "actions": [
                        {
                            "key": "service.name",
                            "action": "upsert",
                            "from_attribute": "k8s.pod.name",
                        }
                    ]
                }
            },
            {"metrics": {"exporters": ["otlp"], "metrics": {"http.requests": "1"}}},
        )
        self.assertTrue(lint_collector_config(cfg)["ok"])

    def test_attributes_processor_identity_edit_flagged(self):
        cfg = config(
            {"attributes": {"actions": [{"key": "service.name", "action": "delete"}]}}
        )
        result = lint_collector_config(cfg)
        self.assertFalse(result["ok"])
        self.assertTrue(any("migrate" in f for f in result["findings"]))

    def test_resource_hardcoded_identity_flagged(self):
        cfg = config(
            {
                "resource": {
                    "actions": [
                        {"key": "host.name", "action": "upsert", "value": "box1"}
                    ]
                }
            }
        )
        self.assertFalse(lint_collector_config(cfg)["ok"])

    def test_non_identity_keys_ok(self):
        cfg = config(
            {"attributes": {"actions": [{"key": "http.route", "action": "delete"}]}}
        )
        self.assertTrue(lint_collector_config(cfg)["ok"])

    def test_unit_collision_flagged(self):
        cfg = config(
            pipelines={
                "metrics/a": {"exporters": ["otlp"], "metrics": {"req.duration": "ms"}},
                "metrics/b": {"exporters": ["otlp"], "metrics": {"req.duration": "s"}},
            }
        )
        result = lint_collector_config(cfg)
        self.assertFalse(result["ok"])
        self.assertTrue(any("collision" in f for f in result["findings"]))

    def test_same_unit_no_collision(self):
        cfg = config(
            pipelines={
                "metrics/a": {"exporters": ["otlp"], "metrics": {"req.duration": "ms"}},
                "metrics/b": {"exporters": ["otlp"], "metrics": {"req.duration": "ms"}},
            }
        )
        self.assertTrue(lint_collector_config(cfg)["ok"])

    def test_different_exporters_no_collision(self):
        cfg = config(
            pipelines={
                "metrics/a": {"exporters": ["otlp"], "metrics": {"req.duration": "ms"}},
                "metrics/b": {
                    "exporters": ["prometheus"],
                    "metrics": {"req.duration": "s"},
                },
            }
        )
        self.assertTrue(lint_collector_config(cfg)["ok"])


if __name__ == "__main__":
    unittest.main()
