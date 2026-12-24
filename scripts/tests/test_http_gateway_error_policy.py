import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from http_gateway_error_policy import (
    classify_upstream_failure,
    is_idempotent_method,
    retry_allowed,
    validate_retry_policy,
)


class GatewayErrorPolicyTest(unittest.TestCase):
    def test_malformed_upstream_is_502(self):
        self.assertEqual(502, classify_upstream_failure("malformed_response"))
        self.assertEqual(502, classify_upstream_failure("truncated_response"))
        self.assertEqual(502, classify_upstream_failure("connection_reset"))

    def test_deadline_expiry_is_504(self):
        self.assertEqual(
            504, classify_upstream_failure("read_deadline_expired")
        )
        self.assertEqual(
            504, classify_upstream_failure("connect_deadline_expired")
        )

    def test_unknown_kind_rejected_not_defaulted(self):
        with self.assertRaises(ValueError):
            classify_upstream_failure("something_else")

    def test_idempotent_methods(self):
        for method in ("GET", "PUT", "DELETE", "HEAD"):
            self.assertTrue(is_idempotent_method(method))
        for method in ("POST", "PATCH"):
            self.assertFalse(is_idempotent_method(method))

    def test_retry_idempotent_without_key(self):
        allowed, _ = retry_allowed("GET", 504)
        self.assertTrue(allowed)

    def test_retry_post_needs_key(self):
        allowed, reason = retry_allowed("POST", 502)
        self.assertFalse(allowed)
        self.assertIn("not idempotent", reason)
        allowed, _ = retry_allowed("POST", 502, idempotency_key="k-1")
        self.assertTrue(allowed)
        allowed, _ = retry_allowed("POST", 502, idempotency_key="  ")
        self.assertFalse(allowed)

    def test_retry_blocked_after_response_started_and_at_cap(self):
        self.assertFalse(
            retry_allowed("GET", 502, response_started=True)[0]
        )
        self.assertFalse(
            retry_allowed("GET", 502, attempt=3, max_attempts=3)[0]
        )
        self.assertFalse(retry_allowed("GET", 500)[0])

    def test_policy_audit(self):
        findings = validate_retry_policy(
            {
                "retry_statuses": [502, 504],
                "distinguish_502_504": True,
                "max_attempts": 3,
            }
        )
        self.assertEqual([], findings)
        codes = {
            f["code"]
            for f in validate_retry_policy(
                {
                    "retry_non_idempotent_without_key": True,
                    "distinguish_502_504": False,
                }
            )
        }
        self.assertEqual({"unsafe-retry", "conflated-gateway-errors"}, codes)


if __name__ == "__main__":
    unittest.main()
