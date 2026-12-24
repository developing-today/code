import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from k8s_leasecandidate_check import (
    elect,
    liveness,
    yield_decision,
    checklist,
    API_VERSION,
)

C = [
    {"name": "new", "emulation_version": "1.32", "ping_time": 95, "renew_time": 96},
    {"name": "old", "emulation_version": "1.31", "ping_time": 95, "renew_time": 96},
]


class T(unittest.TestCase):
    def test_oldest_emulation_wins(self):
        self.assertEqual(elect(C), "old")

    def test_name_tiebreak(self):
        c = [dict(C[0], name="b"), dict(C[0], name="a")]
        self.assertEqual(elect(c), "a")

    def test_liveness_fresh(self):
        self.assertTrue(liveness(C[0], now=100, ping_window=30, renew_window=30)[0])

    def test_stale_ping(self):
        ok, why = liveness(
            dict(C[0], ping_time=10), now=100, ping_window=30, renew_window=30
        )
        self.assertFalse(ok)
        self.assertIn("pingTime", why)

    def test_clock_skew(self):
        self.assertFalse(
            liveness(
                dict(C[0], ping_time=200), now=100, ping_window=30, renew_window=30
            )[0]
        )

    def test_yield_only_when_ready(self):
        self.assertTrue(
            yield_decision(holder="old", preferred_holder="new", candidate_ready=True)[
                0
            ]
        )
        self.assertFalse(
            yield_decision(holder="old", preferred_holder="new", candidate_ready=False)[
                0
            ]
        )
        self.assertFalse(
            yield_decision(holder="old", preferred_holder=None, candidate_ready=True)[0]
        )

    def test_checklist_names_api(self):
        r = checklist(C, holder="old", preferred_holder="new", now=100)
        self.assertEqual(r["api_version"], API_VERSION)
        self.assertTrue(r["yield"])
        self.assertEqual(r["findings"], [])


if __name__ == "__main__":
    unittest.main()
