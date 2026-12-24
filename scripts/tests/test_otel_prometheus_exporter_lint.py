"""prometheusexporter lint tests (#27447). Oracle: exporter README."""
import importlib.util
import unittest
from pathlib import Path

SCRIPT = (Path(__file__).resolve().parents[1]
          / "otel_prometheus_exporter_lint.py")
spec = importlib.util.spec_from_file_location(
    "otel_prometheus_exporter_lint", SCRIPT)
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)

GOOD = {"endpoint": "0.0.0.0:9090"}


def codes(findings):
    return {(level, code) for level, code, _ in findings}


class ExporterLintTest(unittest.TestCase):
    def test_clean_config_with_default_expiration(self):
        self.assertEqual(
            mod.lint_exporter(GOOD, scrape_interval="30s"), [])

    def test_scrape_must_be_strictly_shorter_than_expiration(self):
        findings = mod.lint_exporter(GOOD, scrape_interval="5m")
        self.assertIn(("error", "scrape-vs-expiration"),
                      codes(findings))
        findings = mod.lint_exporter(
            dict(GOOD, metric_expiration="1m"), scrape_interval="90s")
        self.assertIn(("error", "scrape-vs-expiration"),
                      codes(findings))
        findings = mod.lint_exporter(GOOD, scrape_interval="4m")
        self.assertIn(("warning", "scrape-vs-expiration-tight"),
                      codes(findings))

    def test_exemplars_require_open_metrics_and_valid_types(self):
        findings = mod.lint_exporter(
            GOOD, exemplar_types=["histogram"])
        self.assertIn(("error", "exemplars-require-open-metrics"),
                      codes(findings))
        findings = mod.lint_exporter(
            dict(GOOD, enable_open_metrics=True),
            exemplar_types=["histogram", "monotonic_sum"])
        self.assertEqual(findings, [])
        findings = mod.lint_exporter(
            dict(GOOD, enable_open_metrics=True),
            exemplar_types=["gauge"])
        self.assertIn(("error", "exemplar-types"), codes(findings))

    def test_target_info_tradeoffs(self):
        findings = mod.lint_exporter(dict(
            GOOD, resource_to_telemetry_conversion={"enabled": True}))
        self.assertIn(("warning", "resource-promotion-cardinality"),
                      codes(findings))
        findings = mod.lint_exporter(
            dict(GOOD, const_labels={"team": "core"}))
        self.assertIn(
            ("warning", "const-labels-exclude-target-info"),
            codes(findings))

    def test_const_label_and_endpoint_validation(self):
        findings = mod.lint_exporter(
            dict(GOOD, const_labels={"job": "x", "bad-label": "y"}))
        self.assertIn(("error", "const-label-reserved"),
                      codes(findings))
        self.assertIn(("error", "const-label-name"), codes(findings))
        self.assertIn(("error", "endpoint-required"),
                      codes(mod.lint_exporter({})))
        self.assertIn(("error", "endpoint-invalid"),
                      codes(mod.lint_exporter(
                          {"endpoint": "localhost:99999"})))
        self.assertIn(("error", "namespace-invalid"),
                      codes(mod.lint_exporter(
                          dict(GOOD, namespace="9bad"))))

    def test_duration_parsing(self):
        self.assertEqual(mod.parse_duration("5m"), 300.0)
        self.assertEqual(mod.parse_duration("250ms"), 0.25)
        with self.assertRaises(ValueError):
            mod.parse_duration("soon")


if __name__ == "__main__":
    unittest.main()
