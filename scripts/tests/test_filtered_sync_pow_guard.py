import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from filtered_sync_pow_guard import stream_findings, pow_difficulty, pow_findings


class T(unittest.TestCase):
    def test_verified_ok(self):
        self.assertEqual(
            stream_findings(
                {
                    "carrier": "car-merkle",
                    "verification": "merkle-root",
                    "trust_claim": "verified",
                }
            ),
            [],
        )

    def test_verified_needs_method(self):
        self.assertTrue(
            stream_findings({"carrier": "signed-envelope", "trust_claim": "verified"})
        )

    def test_proxy_claimed_verified_refused(self):
        self.assertTrue(
            any(
                "proxy-trusted" in f
                for f in stream_findings(
                    {"carrier": "jetstream-json", "trust_claim": "verified"}
                )
            )
        )

    def test_proxy_labelled_ok(self):
        self.assertEqual(
            stream_findings(
                {"carrier": "proxy-json-relay", "trust_claim": "proxy-trusted"}
            ),
            [],
        )

    def test_unknown_carrier(self):
        self.assertTrue(stream_findings({"carrier": "smoke-signals"}))

    def test_filter_binding(self):
        self.assertTrue(
            stream_findings(
                {"carrier": "car-merkle", "verification": "m", "filter": "x"}
            )
        )

    def test_difficulty_curve(self):
        self.assertEqual(pow_difficulty(0.5), 0)
        self.assertEqual(pow_difficulty(0.6), 16)
        self.assertEqual(pow_difficulty(0.8), 20)
        self.assertEqual(pow_difficulty(0.99), 28)

    def test_relay_findings(self):
        self.assertTrue(
            pow_findings(
                {
                    "public": True,
                    "load_ratio": 0.95,
                    "difficulty_bits": 0,
                    "key_fetches_per_request": 9,
                }
            )
        )
        self.assertEqual(
            pow_findings(
                {
                    "public": True,
                    "adaptive_pow": True,
                    "load_ratio": 0.4,
                    "difficulty_bits": 0,
                    "key_fetches_per_request": 2,
                }
            ),
            [],
        )


if __name__ == "__main__":
    unittest.main()
