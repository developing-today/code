import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from serve_proxy_leg_policy import choose_leg, schedule, ping_due, leg_state, forward


class T(unittest.TestCase):
    def test_connect(self):
        self.assertEqual(choose_leg(connect_allowed=True), "connect")

    def test_ws_fallback(self):
        self.assertEqual(choose_leg(connect_allowed=False), "websocket")

    def test_control_first(self):
        self.assertEqual(
            [c for c, _ in schedule([("bulk", 1), ("interactive", 1), ("control", 1)])],
            ["control", "interactive", "bulk"],
        )

    def test_unknown_class(self):
        with self.assertRaises(ValueError):
            schedule([("urgent", 1)])

    def test_ping(self):
        self.assertTrue(ping_due(idle_s=25))
        self.assertFalse(ping_due(idle_s=24))

    def test_jitter_bound(self):
        with self.assertRaises(ValueError):
            ping_due(idle_s=99, jitter_frac=0.5)

    def test_dead_leg(self):
        self.assertEqual(
            leg_state(unanswered_pings=3, silent=False), "dead-resume-window"
        )
        self.assertEqual(
            leg_state(unanswered_pings=0, silent=True), "silent-resume-window"
        )
        self.assertEqual(leg_state(unanswered_pings=1, silent=False), "live")

    def test_ciphertext_only(self):
        self.assertEqual(
            forward({"leg": "connect", "ciphertext": b"x"})["ciphertext"], b"x"
        )
        with self.assertRaises(ValueError):
            forward({"leg": "connect", "ciphertext": b"x", "plaintext": b"y"})


if __name__ == "__main__":
    unittest.main()
