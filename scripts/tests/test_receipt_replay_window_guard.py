import sys, unittest

sys.path.insert(0, "scripts")
import receipt_replay_window_guard as g


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(g.validate(g.GOOD), [])

    def test_window_over(self):
        self.assertEqual(
            g.validate({**g.GOOD, "window_s": 90000}), ["window-over-bound"]
        )

    def test_window_missing(self):
        self.assertEqual(
            g.validate({k: v for k, v in g.GOOD.items() if k != "window_s"}),
            ["window-missing-or-nonpositive"],
        )

    def test_skew_over(self):
        self.assertEqual(
            g.validate({**g.GOOD, "clock_skew_allowance_s": 301}),
            ["skew-allowance-over-bound"],
        )

    def test_tombstone_short(self):
        self.assertEqual(
            g.validate({**g.GOOD, "tombstone_retention_s": 3600}),
            ["tombstone-retention-too-short"],
        )

    def test_replay_allowed(self):
        self.assertEqual(
            g.validate({**g.GOOD, "replay_after_expiry": "allow"}),
            ["replay-after-expiry-not-refused"],
        )

    def test_client_clock(self):
        self.assertEqual(
            g.validate({**g.GOOD, "expiry_basis": "client-clock"}),
            ["expiry-basis-untrusted"],
        )

    def test_ambiguous_lookup(self):
        self.assertEqual(
            g.validate({**g.GOOD, "expired_receipt_lookup": "maybe"}),
            ["expired-lookup-ambiguous"],
        )


if __name__ == "__main__":
    unittest.main()
