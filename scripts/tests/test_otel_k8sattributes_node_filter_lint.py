import pathlib
import sys
import unittest

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[1]))
import otel_k8sattributes_node_filter_lint as lint


def config(processor, name="k8sattributes"):
    return {"processors": {name: processor}}


class K8sAttributesNodeFilterLintTests(unittest.TestCase):
    def test_explicit_passthrough_false_without_filter_is_flagged(self):
        findings = lint.validate_config(config({"passthrough": False}))
        self.assertEqual(len(findings), 1)
        self.assertIn("cluster-wide", findings[0])

    def test_omitted_passthrough_defaults_to_enrichment_and_is_flagged(self):
        self.assertEqual(len(lint.validate_config(config({}))), 1)

    def test_node_filter_is_allowed(self):
        processor = {"passthrough": False, "filter": {"node": "node-a"}}
        self.assertEqual(lint.validate_config(config(processor)), [])

    def test_node_from_env_var_is_allowed_when_defined(self):
        processor = {
            "filter": {"node_from_env_var": "K8S_NODE_NAME"},
        }
        self.assertEqual(
            lint.validate_config(config(processor), env_names={"K8S_NODE_NAME"}),
            [],
        )

    def test_missing_env_var_definition_is_flagged(self):
        processor = {"filter": {"node_from_env_var": "K8S_NODE_NAME"}}
        findings = lint.validate_config(config(processor), env_names={"OTHER"})
        self.assertEqual(len(findings), 1)
        self.assertIn("not defined", findings[0])

    def test_passthrough_true_is_exempt(self):
        self.assertEqual(lint.validate_config(config({"passthrough": True})), [])

    def test_non_daemonset_is_exempt(self):
        self.assertEqual(
            lint.validate_config(
                config({"passthrough": False}), workload_kind="Deployment"
            ),
            [],
        )

    def test_named_processor_instance_is_checked(self):
        findings = lint.validate_config(
            config({"passthrough": False}, name="k8sattributes/enrich")
        )
        self.assertEqual(len(findings), 1)

    def test_both_node_sources_are_flagged(self):
        processor = {
            "filter": {"node": "node-a", "node_from_env_var": "K8S_NODE_NAME"}
        }
        findings = lint.validate_config(config(processor))
        self.assertTrue(any("choose one node source" in f for f in findings))


if __name__ == "__main__":
    unittest.main()
