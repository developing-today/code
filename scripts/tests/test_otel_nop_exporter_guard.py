import os
import sys
import unittest

sys.path.insert(
    0, os.path.join(os.path.dirname(__file__), "..")
)

from otel_nop_exporter_guard import serialize_exporters, validate_config


def config(pipelines, exporters=None):
    return {
        "exporters": exporters
        if exporters is not None
        else {"nop": {}, "otlp": {"endpoint": "collector:4317"}},
        "service": {"pipelines": pipelines},
    }


class NopExporterGuardTests(unittest.TestCase):
    def test_sole_nop_pipeline_warns_in_production(self):
        findings = validate_config(
            config({"traces": {"exporters": ["nop"]}})
        )
        self.assertEqual([f["level"] for f in findings], ["warning"])
        self.assertEqual(findings[0]["pipeline"], "traces")

    def test_sole_nop_pipeline_ok_for_benchmark(self):
        findings = validate_config(
            config({"traces": {"exporters": ["nop"]}}), benchmark=True
        )
        self.assertEqual(findings, [])

    def test_nop_beside_real_exporter_is_fine(self):
        findings = validate_config(
            config({"metrics": {"exporters": ["nop", "otlp"]}})
        )
        self.assertEqual(findings, [])

    def test_named_nop_instance_counts(self):
        findings = validate_config(
            config(
                {"logs": {"exporters": ["nop/placeholder"]}},
                exporters={"nop/placeholder": {}},
            )
        )
        self.assertEqual([f["level"] for f in findings], ["warning"])

    def test_nop_with_settings_is_error(self):
        findings = validate_config(
            config(
                {"traces": {"exporters": ["otlp"]}},
                exporters={"nop": {"endpoint": "x"}, "otlp": {}},
            )
        )
        self.assertEqual([f["level"] for f in findings], ["error"])

    def test_undefined_exporter_and_empty_pipeline_are_errors(self):
        findings = validate_config(
            config(
                {
                    "traces": {"exporters": ["missing"]},
                    "logs": {"exporters": []},
                }
            )
        )
        self.assertEqual(
            sorted(f["level"] for f in findings), ["error", "error"]
        )

    def test_serialize_makes_nop_explicit(self):
        rendered = serialize_exporters(
            {"nop": None, "otlp": {"endpoint": "collector:4317"}}
        )
        self.assertEqual(rendered["nop"], {})
        self.assertEqual(rendered["otlp"], {"endpoint": "collector:4317"})


if __name__ == "__main__":
    unittest.main()
