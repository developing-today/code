"""HTTP 408 retry policy tests (#25960)."""

import importlib.util
import sys
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "http_408_retry.py"
spec = importlib.util.spec_from_file_location("http_408_retry", SCRIPT)
mod = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = mod
spec.loader.exec_module(mod)
R = mod.Request


class Http408RetryTest(unittest.TestCase):
    def test_idempotent_get_retries_fresh_connection(self):
        d = mod.retry_decision(408, {"Connection": "close"}, R("GET"))
        self.assertEqual(d["action"], "retry")
        self.assertTrue(d["fresh_connection"])

    def test_fresh_connection_even_without_close(self):
        d = mod.retry_decision(408, {}, R("HEAD"))
        self.assertEqual(d["action"], "retry")
        self.assertTrue(d["fresh_connection"])

    def test_post_without_key_never_retries(self):
        d = mod.retry_decision(408, {"Connection": "close"}, R("POST", has_body=True))
        self.assertEqual(d["action"], "no-retry")

    def test_post_with_key_and_replayable_body_retries(self):
        d = mod.retry_decision(408, {}, R("POST", idempotency_key="k-1", has_body=True))
        self.assertEqual(d["action"], "retry")

    def test_blank_key_is_no_key(self):
        d = mod.retry_decision(408, {}, R("PATCH", idempotency_key="  ", has_body=True))
        self.assertEqual(d["action"], "no-retry")

    def test_unreplayable_body_blocks_even_idempotent(self):
        d = mod.retry_decision(408, {}, R("PUT", has_body=True, body_replayable=False))
        self.assertEqual(d["action"], "no-retry")

    def test_attempt_budget_and_non_408(self):
        self.assertEqual(
            mod.retry_decision(408, {}, R("GET", attempt=3))["action"], "no-retry"
        )
        self.assertEqual(mod.retry_decision(503, {}, R("GET"))["action"], "no-retry")

    def test_retry_after_parsed_and_clamped(self):
        d = mod.retry_decision(408, {"Retry-After": "9999"}, R("GET"))
        self.assertEqual(d["retry_after"], mod.MAX_RETRY_AFTER_SECONDS)
        self.assertIsNone(mod.parse_retry_after("Wed, 21 Oct 2015 07:28:00 GMT"))


if __name__ == "__main__":
    unittest.main()
