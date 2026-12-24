import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from edge_held_action_look_guard import decide, evaluate

B = {
    "kind": "owner-comment",
    "looked": True,
    "act_ms": 5000,
    "threshold_ms": 30000,
    "threshold_reason": "6x ACT_MS",
    "elapsed_ms": 60000,
}


class T(unittest.TestCase):
    def test_observed_settles(self):
        self.assertEqual(decide({**B, "observed_done": True}), "settle-done")

    def test_not_done_edge_does(self):
        self.assertEqual(decide(B), "edge-do")

    def test_too_soon_held(self):
        self.assertEqual(decide({**B, "elapsed_ms": 1000}), "leave-held")

    def test_unobservable_left(self):
        self.assertEqual(decide({**B, "kind": "opaque"}), "leave-held")

    def test_host_reported(self):
        self.assertEqual(decide({**B, "host_reported": True}), "hand-to-host")

    def test_never_looked(self):
        self.assertTrue(
            any("never looked" in x for x in evaluate({**B, "looked": False}))
        )

    def test_short_threshold(self):
        self.assertTrue(
            any("ACT_MS" in x for x in evaluate({**B, "threshold_ms": 6000}))
        )

    def test_clean(self):
        self.assertEqual(evaluate(B), [])


if __name__ == "__main__":
    unittest.main()
