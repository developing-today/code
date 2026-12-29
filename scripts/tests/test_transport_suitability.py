import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import transport_suitability as ts  # noqa: E402

VALID = {
    "latency_class": "realtime",
    "target_tick_hz": 30,
    "max_comfortable_rtt_ms": 120,
    "min_carrier_tier": 1,
    "supports_asymmetric": True,
    "preferred_carriers": ["ws", "quic"],
    "degraded_carriers": ["rest"],
    "degraded_warning": "polling adds up to a second of latency",
}


class TransportSuitabilityTest(unittest.TestCase):
    def test_valid_declaration(self):
        self.assertEqual(ts.validate_declaration(VALID), [])

    def test_realtime_rest_only_rejected(self):
        decl = {
            **VALID,
            "preferred_carriers": ["rest"],
            "degraded_carriers": [],
            "min_carrier_tier": 0,
        }
        errors = ts.validate_declaration(decl)
        self.assertTrue(any("polling" in e for e in errors), errors)

    def test_degraded_requires_warning_and_no_overlap(self):
        decl = {**VALID, "degraded_warning": ""}
        self.assertTrue(
            any("degraded_warning" in e for e in ts.validate_declaration(decl))
        )
        decl = {**VALID, "degraded_carriers": ["ws"]}
        self.assertTrue(
            any("both preferred" in e for e in ts.validate_declaration(decl))
        )

    def test_min_tier_must_be_reachable(self):
        decl = {**VALID, "min_carrier_tier": 3, "preferred_carriers": ["sse"]}
        self.assertTrue(
            any("min_carrier_tier" in e for e in ts.validate_declaration(decl))
        )

    def test_unknown_field_and_carrier_rejected(self):
        decl = {**VALID, "preferred_carriers": ["carrier-pigeon"], "surprise": 1}
        errors = ts.validate_declaration(decl)
        self.assertTrue(any("unknown fields" in e for e in errors), errors)
        self.assertTrue(any("unknown carriers" in e for e in errors), errors)

    def test_preflight_rest_only_warns_with_upgrade_hints(self):
        ok, advisories = ts.preflight(VALID, ["rest"])
        self.assertFalse(ok)  # rest tier 0 < min tier 1
        joined = " ".join(advisories)
        self.assertIn("polling-latency warning", joined)
        self.assertIn("WS/QUIC", joined)
        self.assertIn("degraded carrier", joined)

    def test_preflight_good_client_and_rtt_advisory(self):
        ok, advisories = ts.preflight(VALID, ["ws"], rtt_ms=50)
        self.assertTrue(ok)
        self.assertEqual(advisories, [])
        ok, advisories = ts.preflight(VALID, ["ws"], rtt_ms=500)
        self.assertTrue(ok)
        self.assertTrue(any("exceeds" in a for a in advisories))


if __name__ == "__main__":
    unittest.main()
