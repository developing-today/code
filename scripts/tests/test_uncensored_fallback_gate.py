import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))

from uncensored_fallback_gate import (
    classify_rejection,
    fallback_decision,
    missing_evidence,
    telemetry_record,
)


def candidate(**overrides):
    base = {
        "provider": "example",
        "model_id": "model-1",
        "endpoint": "https://example.invalid/v1",
        "context_window": 32768,
        "pricing": "recorded",
        "tool_calling_tested": True,
        "retention_terms_verified": True,
        "identity_verified": True,
    }
    base.update(overrides)
    return base


class UncensoredFallbackGateTest(unittest.TestCase):
    def test_content_policy_does_not_poison_route_health(self):
        result = classify_rejection({"code": "content_policy", "message": "refused"})
        self.assertEqual(result["kind"], "content_policy")
        self.assertTrue(result["fallback_eligible"])
        self.assertEqual(result["route_health_effect"], "none")

    def test_rate_limit_is_not_fallback_eligible(self):
        result = classify_rejection({"status": 429, "message": "rate limit"})
        self.assertFalse(result["fallback_eligible"])
        self.assertEqual(result["route_health_effect"], "normal")

    def test_complete_candidate_allowed_once(self):
        decision = fallback_decision(
            rejection={"message": "content policy refusal"},
            candidate=candidate(),
            data_class="internal",
            lawful_work_attested=True,
        )
        self.assertTrue(decision["allowed"])
        self.assertEqual(decision["scope"], "single_request_only")

    def test_second_failover_refused(self):
        decision = fallback_decision(
            rejection={"code": "content_policy"},
            candidate=candidate(),
            data_class="public",
            lawful_work_attested=True,
            already_failed_over=True,
        )
        self.assertFalse(decision["allowed"])

    def test_unverified_candidate_evidence_refused(self):
        incomplete = candidate(identity_verified=False, tool_calling_tested=False)
        self.assertIn("identity_verified", missing_evidence(incomplete))
        decision = fallback_decision(
            rejection={"code": "content_policy"},
            candidate=incomplete,
            data_class="public",
            lawful_work_attested=True,
        )
        self.assertFalse(decision["allowed"])

    def test_sensitive_and_secret_data_gates(self):
        sensitive = fallback_decision(
            rejection={"code": "content_policy"},
            candidate=candidate(),
            data_class="sensitive",
            lawful_work_attested=True,
        )
        self.assertFalse(sensitive["allowed"])
        approved = fallback_decision(
            rejection={"code": "content_policy"},
            candidate=candidate(zero_retention_verified=True),
            data_class="sensitive",
            lawful_work_attested=True,
            explicit_sensitive_approval=True,
        )
        self.assertTrue(approved["allowed"])
        secret = fallback_decision(
            rejection={"code": "content_policy"},
            candidate=candidate(zero_retention_verified=True),
            data_class="secret",
            lawful_work_attested=True,
            explicit_sensitive_approval=True,
        )
        self.assertFalse(secret["allowed"])

    def test_default_pool_and_telemetry_content_bans(self):
        decision = fallback_decision(
            rejection={"code": "content_policy"},
            candidate=candidate(general_pool_member=True),
            data_class="public",
            lawful_work_attested=True,
        )
        self.assertFalse(decision["allowed"])
        record = telemetry_record(
            provider="example",
            model_id="model-1",
            rejection_kind="content_policy",
            outcome="accepted",
        )
        self.assertFalse(record["prompt_content_recorded"])


if __name__ == "__main__":
    unittest.main()
