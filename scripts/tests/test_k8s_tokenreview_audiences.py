"""TokenReview audience-intersection tests (#25952)."""

import importlib.util
import sys
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "k8s_tokenreview_audiences.py"
spec = importlib.util.spec_from_file_location("k8s_tokenreview_audiences", SCRIPT)
mod = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = mod
spec.loader.exec_module(mod)

AUTH = {"authenticated": True, "user": {"username": "sa"}}


class TokenReviewAudiencesTest(unittest.TestCase):
    def test_intersecting_audience_accepted(self):
        ok, _ = mod.enforce(["api"], {**AUTH, "audiences": ["other", "api"]})
        self.assertTrue(ok)

    def test_mismatched_audience_rejected(self):
        ok, reason = mod.enforce(["api"], {**AUTH, "audiences": ["other"]})
        self.assertFalse(ok)
        self.assertIn("mismatch", reason)

    def test_empty_status_audiences_rejected_when_requested(self):
        ok, _ = mod.enforce(["api"], {**AUTH, "audiences": []})
        self.assertFalse(ok)

    def test_no_requested_audiences_accepts_authenticated(self):
        ok, _ = mod.enforce([], dict(AUTH))
        self.assertTrue(ok)
        ok, _ = mod.enforce(None, dict(AUTH))
        self.assertTrue(ok)

    def test_unauthenticated_and_error_rejected(self):
        self.assertFalse(mod.enforce(["api"], {"authenticated": False})[0])
        self.assertFalse(
            mod.enforce(["api"], {**AUTH, "error": "boom", "audiences": ["api"]})[0]
        )

    def test_missing_username_rejected(self):
        ok, _ = mod.enforce(
            ["api"], {"authenticated": True, "user": {}, "audiences": ["api"]}
        )
        self.assertFalse(ok)

    def test_ttl_within_slo_clean(self):
        self.assertEqual(mod.evaluate_cache_ttl(60, revocation_slo_seconds=120), [])

    def test_ttl_exceeding_slo_and_ceiling_flagged(self):
        findings = mod.evaluate_cache_ttl(600, revocation_slo_seconds=120)
        self.assertTrue(any("revocation SLO" in f for f in findings))
        self.assertTrue(any("ceiling" in f for f in findings))

    def test_zero_and_negative_ttl(self):
        self.assertTrue(
            any(
                "disabled" in f
                for f in mod.evaluate_cache_ttl(0, revocation_slo_seconds=60)
            )
        )
        self.assertTrue(mod.evaluate_cache_ttl(-1, revocation_slo_seconds=60))


if __name__ == "__main__":
    unittest.main()
