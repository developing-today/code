import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from otel_metric_identity_lint import lint_config, errors  # noqa: E402


def cfg(actions, pipeline="metrics", temporality=None, key="k8s.pod.name"):
    pipe = {"processors": ["resource/x"]}
    if temporality:
        pipe["temporality"] = temporality
    return {
        "processors": {"resource/x": {"attributes": [
            {"key": key, "action": a} for a in actions]}},
        "service": {"pipelines": {pipeline: pipe}},
    }


class TestLint(unittest.TestCase):
    def test_delete_pod_name_cumulative_is_error(self):
        self.assertEqual(len(errors(lint_config(cfg(["delete"])))), 1)

    def test_update_service_instance_id_is_error(self):
        f = lint_config(cfg(["update"], key="service.instance.id"))
        self.assertEqual(errors(f)[0]["code"], "metric-identity-destroyed")

    def test_insert_is_not_destructive(self):
        self.assertEqual(errors(lint_config(cfg(["insert"]))), [])

    def test_non_identifying_delete_ok(self):
        self.assertEqual(errors(lint_config(cfg(["delete"], key="env"))), [])

    def test_delta_pipeline_only_warns(self):
        f = lint_config(cfg(["delete"], temporality="delta"))
        self.assertEqual(errors(f), [])
        self.assertTrue(any(x["severity"] == "warning" for x in f))

    def test_logs_pipeline_only_warns(self):
        self.assertEqual(errors(lint_config(cfg(["delete"], "logs"))), [])

    def test_migration_tracked(self):
        f = lint_config(cfg(["insert"]))
        self.assertTrue(any(x["code"] == "resourceprocessor-migration"
                            for x in f))

    def test_transform_processor_not_flagged(self):
        config = {"processors": {"transform/x": {}},
                  "service": {"pipelines": {"metrics": {
                      "processors": ["transform/x"]}}}}
        self.assertEqual(lint_config(config), [])


if __name__ == "__main__":
    unittest.main()
