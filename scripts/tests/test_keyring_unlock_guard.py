import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from keyring_unlock_guard import evaluate  # noqa: E402

OK = {
    "collection_locked": False,
    "daemon_restarted_out_of_session": True,
    "cached_password_available": True,
    "auto_unlock_wired": True,
    "password_stash_wired": True,
    "plaintext_password_on_disk": False,
    "consumer_error": None,
}


class TestKeyringUnlockGuard(unittest.TestCase):
    def test_unlocked_after_restart_ok(self):
        self.assertEqual(evaluate(OK), [])

    def test_plaintext_always_finding(self):
        self.assertIn(
            "plaintext-password-on-disk",
            evaluate({**OK, "plaintext_password_on_disk": True}),
        )

    def test_locked_no_cache_named(self):
        got = evaluate(
            {**OK, "collection_locked": True, "cached_password_available": False}
        )
        self.assertIn("locked-no-cached-password", got)

    def test_locked_cache_no_wiring(self):
        got = evaluate({**OK, "collection_locked": True, "auto_unlock_wired": False})
        self.assertIn("auto-unlock-not-wired", got)
        self.assertIn("restart-bypasses-pam-unlock", got)

    def test_locked_cache_wired_will_reunlock(self):
        self.assertEqual(evaluate({**OK, "collection_locked": True}), [])

    def test_stash_must_be_wired(self):
        self.assertIn(
            "password-stash-not-wired", evaluate({**OK, "password_stash_wired": False})
        )

    def test_consumer_locked_inconsistency(self):
        got = evaluate({**OK, "consumer_error": "Cannot delete a locked item"})
        self.assertIn("consumer-locked-but-collection-unlocked", got)

    def test_pre_login_locked_is_named_not_silent(self):
        got = evaluate(
            {
                **OK,
                "collection_locked": True,
                "cached_password_available": False,
                "daemon_restarted_out_of_session": False,
            }
        )
        self.assertEqual(got, ["locked-no-cached-password"])


if __name__ == "__main__":
    unittest.main()
