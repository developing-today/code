import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from otel_memory_limiter_lint import validate_config


def clean_config():
    return {
        "processors": {
            "memory_limiter": {
                "check_interval": "1s",
                "limit_mib": 1500,
                "spike_limit_mib": 300,
            },
            "batch": {},
        },
        "service": {
            "pipelines": {
                "traces": {"processors": ["memory_limiter", "batch"]},
                "metrics": {"processors": ["memory_limiter", "batch"]},
            }
        },
        "alert_rules": ["otelcol_processor_refused_spans > 0"],
    }


class OtelMemoryLimiterLintTest(unittest.TestCase):
    def test_clean_config_passes(self):
        errors, warnings = validate_config(clean_config())
        self.assertEqual([], errors)
        self.assertEqual([], warnings)

    def test_limiter_must_be_first_in_every_pipeline(self):
        config = clean_config()
        config["service"]["pipelines"]["metrics"]["processors"] = [
            "batch",
            "memory_limiter",
        ]
        errors, _ = validate_config(config)
        self.assertEqual(1, len(errors))
        self.assertIn("must be first", errors[0])

    def test_missing_limiter_is_error(self):
        config = clean_config()
        config["service"]["pipelines"]["traces"]["processors"] = ["batch"]
        errors, _ = validate_config(config)
        self.assertTrue(any("no memory_limiter" in e for e in errors))

    def test_spike_buffer_at_least_twenty_percent(self):
        config = clean_config()
        config["processors"]["memory_limiter"]["spike_limit_mib"] = 100
        errors, _ = validate_config(config)
        self.assertTrue(any("under 20%" in e for e in errors))
        config = clean_config()
        del config["processors"]["memory_limiter"]["spike_limit_mib"]
        errors, _ = validate_config(config)
        self.assertTrue(any("no spike_limit_mib" in e for e in errors))

    def test_percentage_form_and_named_instance(self):
        config = clean_config()
        config["processors"] = {
            "memory_limiter/logs": {
                "check_interval": "1s",
                "limit_percentage": 80,
                "spike_limit_percentage": 20,
            },
            "batch": {},
        }
        for pipeline in config["service"]["pipelines"].values():
            pipeline["processors"] = ["memory_limiter/logs", "batch"]
        errors, warnings = validate_config(config)
        self.assertEqual([], errors)
        self.assertEqual([], warnings)

    def test_alert_rules_wiring(self):
        config = clean_config()
        del config["alert_rules"]
        errors, warnings = validate_config(config)
        self.assertEqual([], errors)
        self.assertEqual(1, len(warnings))
        config["alert_rules"] = ["up == 0"]
        errors, _ = validate_config(config)
        self.assertTrue(any("otelcol_processor_refused" in e for e in errors))

    def test_undefined_and_unused_instances(self):
        config = clean_config()
        config["processors"]["memory_limiter/spare"] = {
            "check_interval": "1s",
            "limit_mib": 100,
            "spike_limit_mib": 20,
        }
        errors, warnings = validate_config(config)
        self.assertEqual([], errors)
        self.assertTrue(any("used by no pipeline" in w for w in warnings))
        config = clean_config()
        del config["processors"]["memory_limiter"]
        errors, _ = validate_config(config)
        self.assertTrue(any("not defined" in e for e in errors))


if __name__ == "__main__":
    unittest.main()


class OtelMemoryLimiterThresholdTest(unittest.TestCase):
    """#25576: exactly one limit form, spike < limit, check_interval != 0."""

    def test_both_limit_forms_rejected(self):
        config = clean_config()
        config["processors"]["memory_limiter"]["limit_percentage"] = 80
        config["processors"]["memory_limiter"]["spike_limit_percentage"] = 20
        errors, _ = validate_config(config)
        self.assertTrue(any("exactly one" in e for e in errors))

    def test_spike_must_be_below_limit(self):
        config = clean_config()
        config["processors"]["memory_limiter"]["spike_limit_mib"] = 1500
        errors, _ = validate_config(config)
        self.assertTrue(any("must be < limit_mib" in e for e in errors))

    def test_zero_check_interval_rejected(self):
        for value in ("0s", "0ms", 0):
            config = clean_config()
            config["processors"]["memory_limiter"]["check_interval"] = value
            errors, _ = validate_config(config)
            self.assertTrue(any("check_interval" in e for e in errors), value)
