import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))

from otel_zpages_validator import (
    SUPPORT_BUNDLE_BEHAVIOURS,
    parse_yaml_subset,
    validate_config,
)


def config(**overrides):
    base = {
        "extensions": {"zpages": {}},
        "service": {"extensions": ["zpages"]},
    }
    base.update(overrides)
    return base


class ZpagesValidatorTests(unittest.TestCase):
    def test_no_zpages_no_findings(self):
        errors, warnings = validate_config({"service": {}})
        self.assertEqual(errors, [])
        self.assertEqual(warnings, [])

    def test_traces_level_none_is_error(self):
        cfg = config(
            service={
                "extensions": ["zpages"],
                "telemetry": {"traces": {"level": "none"}},
            }
        )
        errors, _ = validate_config(cfg)
        self.assertEqual(len(errors), 1)
        self.assertIn("TracerProvider", errors[0])

    def test_traces_level_detailed_ok(self):
        cfg = config(
            service={
                "extensions": ["zpages"],
                "telemetry": {"traces": {"level": "detailed"}},
            }
        )
        errors, warnings = validate_config(cfg)
        self.assertEqual(errors, [])
        self.assertEqual(warnings, [])

    def test_nonlocalhost_support_bundle_warns(self):
        cfg = config(
            extensions={
                "zpages": {"support_bundle": {"endpoint": "0.0.0.0:55679"}}
            }
        )
        _, warnings = validate_config(cfg)
        self.assertTrue(any("non-localhost" in w for w in warnings))

    def test_nonlocalhost_with_authenticator_ok(self):
        cfg = config(
            extensions={
                "zpages": {
                    "support_bundle": {
                        "endpoint": "0.0.0.0:55679",
                        "auth": {"authenticator": "oidc"},
                    }
                }
            }
        )
        _, warnings = validate_config(cfg)
        self.assertEqual(warnings, [])

    def test_localhost_support_bundle_ok(self):
        cfg = config(
            extensions={
                "zpages": {"support_bundle": {"endpoint": "127.0.0.1:55679"}}
            }
        )
        _, warnings = validate_config(cfg)
        self.assertEqual(warnings, [])

    def test_defined_not_enabled_warns(self):
        cfg = config(service={"extensions": []})
        _, warnings = validate_config(cfg)
        self.assertTrue(any("not enabled" in w for w in warnings))

    def test_support_bundle_behaviours_documented(self):
        self.assertIn(400, SUPPORT_BUNDLE_BEHAVIOURS)
        self.assertIn(429, SUPPORT_BUNDLE_BEHAVIOURS)
        self.assertIn("single-flight", SUPPORT_BUNDLE_BEHAVIOURS[429])

    def test_parse_yaml_subset(self):
        text = (
            "extensions:\n"
            "  zpages:\n"
            "    support_bundle:\n"
            "      endpoint: 0.0.0.0:55679\n"
            "service:\n"
            "  extensions: [zpages]\n"
            "  telemetry:\n"
            "    traces:\n"
            "      level: none\n"
        )
        errors, warnings = validate_config(parse_yaml_subset(text))
        self.assertEqual(len(errors), 1)
        self.assertTrue(any("non-localhost" in w for w in warnings))


if __name__ == "__main__":
    unittest.main()
