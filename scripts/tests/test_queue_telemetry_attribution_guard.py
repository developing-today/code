import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from queue_telemetry_attribution_guard import evaluate  # noqa: E402


FIELDS = ("provider", "model", "variant", "session")
BASE = {f"{p}_{f}": f"{f}-x" for p in ("claim", "complete") for f in FIELDS}


class TestGuard(unittest.TestCase):
    def test_consistent_healthy(self):
        self.assertEqual(evaluate(BASE), [])

    def test_provider_mismatch(self):
        self.assertIn(
            "provider-attribution-mismatch",
            evaluate({**BASE, "complete_provider": "other"}),
        )

    def test_model_mismatch(self):
        self.assertIn(
            "model-attribution-mismatch", evaluate({**BASE, "complete_model": "other"})
        )

    def test_session_mismatch(self):
        self.assertIn(
            "session-attribution-mismatch", evaluate({**BASE, "complete_session": "s2"})
        )

    def test_variant_dropped(self):
        self.assertIn(
            "variant-dropped-on-complete", evaluate({**BASE, "complete_variant": None})
        )

    def test_whitespace_stamp(self):
        self.assertIn(
            "whitespace-only-model-stamp", evaluate({**BASE, "complete_model": "  "})
        )

    def test_complete_without_claim_stamps(self):
        s = {**BASE, **{f"claim_{f}": None for f in FIELDS}}
        self.assertIn("complete-without-claim-stamps", evaluate(s))

    def test_surrounding_whitespace_not_mismatch(self):
        self.assertEqual(evaluate({**BASE, "complete_model": " model-x "}), [])


if __name__ == "__main__":
    unittest.main()
