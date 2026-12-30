import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from seat_binary_convergence import *


class T(unittest.TestCase):
    def test_up_to_date(self):
        self.assertEqual(decide(State("fleet", "2", "2")).action, "up-to-date")

    def test_behind_fetches(self):
        self.assertEqual(decide(State("op", "1", "2")).action, "fetch")

    def test_bad_checksum_retains(self):
        d = decide(State("op", "1", "2", checksum_ok=False, safe_window=True))
        self.assertEqual(d.action, "retain")
        self.assertTrue(d.retain_prior)

    def test_pending_window(self):
        self.assertEqual(
            decide(State("restic", "1", "2", checksum_ok=True)).action, "pending-swap"
        )

    def test_refresh_deferred(self):
        self.assertEqual(
            decide(
                State(
                    "bws", "1", "2", checksum_ok=True, safe_window=True, refreshing=True
                )
            ).action,
            "deferred-refresh",
        )

    def test_swap_retains_until_health(self):
        d = decide(State("fleet", "1", "2", checksum_ok=True, safe_window=True))
        self.assertEqual(d.action, "swap")
        self.assertTrue(d.retain_prior)
        d = decide(
            State("fleet", "1", "2", checksum_ok=True, safe_window=True, health_ok=True)
        )
        self.assertFalse(d.retain_prior)

    def test_failed_health_retains(self):
        self.assertEqual(
            decide(
                State(
                    "fleet",
                    "1",
                    "2",
                    checksum_ok=True,
                    safe_window=True,
                    health_ok=False,
                )
            ).action,
            "retain",
        )

    def test_unpinned_and_census(self):
        with self.assertRaises(ValueError):
            decide(State("nope", "1", "2"))
        self.assertIn(
            "pending-swap", census([State("op", "1", "2", checksum_ok=True)])["op"]
        )


if __name__ == "__main__":
    unittest.main()
