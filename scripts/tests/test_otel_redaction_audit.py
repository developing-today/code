"""OTel redactionprocessor audit tests (#25877)."""

import importlib.util
import sys
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "otel_redaction_audit.py"
spec = importlib.util.spec_from_file_location("otel_redaction_audit", SCRIPT)
mod = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = mod
spec.loader.exec_module(mod)


def config(**overrides):
    base = {
        "allowed_keys": ["service.name", "http.method"],
        "blocked_values": [r"AKIA[0-9A-Z]{16}"],
        "hash_values": True,
        "hash_function": "hmac-sha256",
    }
    base.update(overrides)
    return base


class OtelRedactionAuditTest(unittest.TestCase):
    def test_sound_config(self):
        self.assertEqual(mod.validate_config(config()), [])

    def test_missing_allowlist_fails_closed_check(self):
        findings = mod.validate_config(config(allowed_keys=None))
        self.assertTrue(any("fail-closed" in f for f in findings))

    def test_wildcard_allowlist_fails_open(self):
        findings = mod.validate_config(config(allowed_keys=["*"]))
        self.assertTrue(any("fails open" in f for f in findings))

    def test_ignored_overlap_flagged(self):
        findings = mod.validate_config(config(ignored_keys=["service.name"]))
        self.assertTrue(any("ignored_keys overlap" in f for f in findings))

    def test_both_value_lists_need_acknowledgement(self):
        findings = mod.validate_config(config(allowed_values=["public-token"]))
        self.assertTrue(any("allowed_values wins" in f for f in findings))
        self.assertEqual(
            mod.validate_config(
                config(
                    allowed_values=["public-token"], value_precedence_acknowledged=True
                )
            ),
            [],
        )

    def test_weak_hash_rejected(self):
        for weak in ("md5", "sha1", ""):
            findings = mod.validate_config(config(hash_function=weak))
            self.assertTrue(any("hash" in f for f in findings), weak)

    def test_sha3_hash_accepted(self):
        self.assertEqual(mod.validate_config(config(hash_function="sha3-256")), [])

    def test_nested_quantifier_flagged(self):
        findings = mod.validate_config(config(blocked_values=[r"(a+)+$"]))
        self.assertTrue(any("nested quantifier" in f for f in findings))

    def test_pipeline_only_checks_redaction(self):
        result = mod.validate_pipeline(
            {
                "processors": {
                    "batch": {},
                    "redaction": config(),
                    "redaction/strict": config(allowed_keys=["*"]),
                }
            }
        )
        self.assertFalse(result["ok"])
        self.assertIn("redaction/strict", result["findings"])
        self.assertNotIn("batch", result["findings"])


if __name__ == "__main__":
    unittest.main()
