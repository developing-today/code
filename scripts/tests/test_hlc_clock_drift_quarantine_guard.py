import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from hlc_clock_drift_quarantine_guard import check_envelopes

GOOD = [
    {
        "peer": "a",
        "hlc_physical_ms": 1000,
        "local_physical_ms": 990,
        "max_offset_ms": 5000,
        "disposition": "accepted",
    }
]


def variant(**kw):
    d = dict(GOOD[0])
    d.update(kw)
    return [d]


class TestHlcClockDriftQuarantineGuard(unittest.TestCase):
    def test_good_passes(self):
        self.assertEqual(check_envelopes(GOOD), [])

    def test_over_offset_accepted(self):
        self.assertTrue(
            any(
                "not quarantined" in f
                for f in check_envelopes(variant(hlc_physical_ms=999999))
            )
        )

    def test_over_offset_quarantined(self):
        self.assertEqual(
            check_envelopes(variant(hlc_physical_ms=999999, disposition="quarantined")),
            [],
        )

    def test_over_offset_rejected(self):
        self.assertEqual(
            check_envelopes(variant(hlc_physical_ms=999999, disposition="rejected")), []
        )

    def test_max_offset_unset(self):
        self.assertTrue(
            any(
                "max_offset unset" in f
                for f in check_envelopes(variant(max_offset_ms=None))
            )
        )

    def test_timing_unknown(self):
        self.assertTrue(
            any(
                "timing unknown" in f
                for f in check_envelopes(variant(hlc_physical_ms=None))
            )
        )

    def test_advanced_local_clock(self):
        fs = check_envelopes(
            variant(
                hlc_physical_ms=999999,
                disposition="quarantined",
                advanced_local_clock=True,
            )
        )
        self.assertTrue(any("advanced local clock" in f for f in fs))

    def test_unknown_disposition(self):
        self.assertTrue(
            any(
                "unknown disposition" in f
                for f in check_envelopes(variant(disposition="merged"))
            )
        )


if __name__ == "__main__":
    unittest.main()
