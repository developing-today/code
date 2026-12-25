import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from seat_binary_pending_swap_guard import validate_pending_swap

REC = {
    "binary": "fleet",
    "checksum_verified": True,
    "prior_binary_retained": True,
    "pending_age_seconds": 3600,
    "safe_window_declared": True,
    "installed_version": "1.0",
    "pinned_version": "1.1",
}


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(validate_pending_swap(REC), [])

    def test_unpinned_refused(self):
        self.assertTrue(validate_pending_swap(dict(REC, binary="curl")))

    def test_unverified_checksum_refused(self):
        self.assertTrue(validate_pending_swap(dict(REC, checksum_verified=False)))

    def test_forced_during_refresh_refused(self):
        self.assertTrue(
            validate_pending_swap(dict(REC, swap_forced_during_refresh=True))
        )

    def test_broker_restart_refused(self):
        self.assertTrue(
            validate_pending_swap(
                dict(REC, binary="bws", broker_restarted_during_refresh=True)
            )
        )

    def test_prior_not_retained_refused(self):
        self.assertTrue(validate_pending_swap(dict(REC, prior_binary_retained=False)))

    def test_stale_unreported_refused(self):
        self.assertTrue(
            validate_pending_swap(dict(REC, pending_age_seconds=8 * 86_400))
        )

    def test_no_safe_window_refused(self):
        self.assertTrue(validate_pending_swap(dict(REC, safe_window_declared=False)))


if __name__ == "__main__":
    unittest.main()
