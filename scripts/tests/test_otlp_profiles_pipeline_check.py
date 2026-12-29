import copy
import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from otlp_profiles_pipeline_check import (  # noqa: E402
    GOOD_CONFIG,
    overhead_verdict,
    validate_pipeline,
)


class TestPipeline(unittest.TestCase):
    def test_good_config_isolated(self):
        self.assertEqual(validate_pipeline(GOOD_CONFIG), [])

    def test_missing_profiles_pipeline(self):
        self.assertTrue(validate_pipeline({}))
        self.assertTrue(validate_pipeline({"service": {"pipelines": {"traces": {}}}}))

    def test_shared_receiver_not_isolated(self):
        cfg = copy.deepcopy(GOOD_CONFIG)
        cfg["service"]["pipelines"]["profiles"]["receivers"] = ["otlp"]
        findings = validate_pipeline(cfg)
        self.assertTrue(any("not isolated" in f for f in findings), findings)

    def test_shared_exporter_not_isolated(self):
        cfg = copy.deepcopy(GOOD_CONFIG)
        cfg["service"]["pipelines"]["profiles"]["exporters"] = ["otlp/prod"]
        findings = validate_pipeline(cfg)
        self.assertTrue(any("exporter" in f for f in findings), findings)

    def test_production_port_refused(self):
        cfg = copy.deepcopy(GOOD_CONFIG)
        cfg["receivers"]["otlp/profiles"]["protocols"]["grpc"]["endpoint"] = (
            "0.0.0.0:4318"
        )
        findings = validate_pipeline(cfg)
        self.assertTrue(any("production OTLP port" in f for f in findings), findings)

    def test_missing_processors(self):
        cfg = copy.deepcopy(GOOD_CONFIG)
        cfg["service"]["pipelines"]["profiles"]["processors"] = []
        findings = validate_pipeline(cfg)
        self.assertEqual(len([f for f in findings if "processor" in f]), 2, findings)

    def test_correlation_required(self):
        cfg = copy.deepcopy(GOOD_CONFIG)
        cfg["service"]["pipelines"]["profiles"]["correlation"] = {}
        findings = validate_pipeline(cfg)
        self.assertTrue(any("service.name" in f for f in findings), findings)
        self.assertTrue(any("span" in f for f in findings), findings)


class TestOverhead(unittest.TestCase):
    def test_within_budget_goes(self):
        verdict = overhead_verdict(
            {"build_seconds": 200, "runtime_seconds": 100},
            {"build_seconds": 210, "runtime_seconds": 102},
        )
        self.assertTrue(verdict["go"], verdict)
        self.assertAlmostEqual(verdict["runtime_overhead_pct"], 2.0)

    def test_runtime_over_budget_no_go(self):
        verdict = overhead_verdict(
            {"build_seconds": 200, "runtime_seconds": 100},
            {"build_seconds": 201, "runtime_seconds": 110},
        )
        self.assertFalse(verdict["go"])

    def test_unmeasured_is_no_go(self):
        self.assertFalse(overhead_verdict({}, {})["go"])
        self.assertFalse(
            overhead_verdict(
                {"build_seconds": 0, "runtime_seconds": 1},
                {"build_seconds": 1, "runtime_seconds": 1},
            )["go"]
        )


if __name__ == "__main__":
    unittest.main()
