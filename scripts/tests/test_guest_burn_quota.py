import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from guest_burn_quota import QuotaLedger  # noqa: E402


class GuestBurnQuotaTest(unittest.TestCase):
    def test_guest_burns_against_sponsor_budget(self):
        led = QuotaLedger(budget=100, window=60)
        ok, _ = led.admit("acct", "g1", "grant-1", 40, now=1000)
        self.assertTrue(ok)
        self.assertEqual(led.remaining(1000), 60)

    def test_guest_cap_limits_single_guest_share(self):
        led = QuotaLedger(budget=100, window=60)
        self.assertTrue(led.admit("a", "g1", "gr", 50, now=0)[0])
        ok, why = led.admit("a", "g1", "gr", 1, now=1)
        self.assertFalse(ok)
        self.assertIn("guest cap", why)

    def test_refusal_is_atomic_no_partial_burn(self):
        led = QuotaLedger(budget=100, window=60)
        led.admit("a", "g1", "gr", 50, now=0)
        led.admit("a", "g2", "gr", 40, now=0)
        ok, _ = led.admit("a", "g2", "gr", 20, now=1)
        self.assertFalse(ok)
        self.assertEqual(led.remaining(1), 10)
        self.assertEqual(len(led.audit), 2)

    def test_audit_carries_grant_id(self):
        led = QuotaLedger(budget=100, window=60)
        led.admit("acct", "g1", "grant-9", 10, now=5)
        self.assertEqual(led.audit[0]["grant_id"], "grant-9")
        self.assertEqual(led.audit[0]["account"], "acct")

    def test_window_reset_does_not_leak_usage(self):
        led = QuotaLedger(budget=100, window=60)
        led.admit("a", "g1", "gr", 50, now=1000)
        self.assertEqual(led.remaining(1000 + 60), 100)
        self.assertEqual(led.guest_remaining("g1", 1000 + 60), 50)

    def test_many_guests_cannot_exceed_account_budget(self):
        led = QuotaLedger(budget=100, window=60)
        admitted = sum(
            led.admit("a", f"g{i}", "gr", 50, now=0)[0] for i in range(10))
        self.assertEqual(admitted, 2)
        self.assertEqual(led.remaining(0), 0)

    def test_invalid_amounts_refused(self):
        led = QuotaLedger(budget=100, window=60)
        for amount in (0, -5, 1.5, "10"):
            self.assertFalse(led.admit("a", "g", "gr", amount, now=0)[0])
        self.assertEqual(led.remaining(0), 100)

    def test_missing_identity_refused(self):
        led = QuotaLedger(budget=100, window=60)
        self.assertFalse(led.admit("", "g", "gr", 1, now=0)[0])
        self.assertFalse(led.admit("a", "", "gr", 1, now=0)[0])
        self.assertFalse(led.admit("a", "g", "", 1, now=0)[0])


if __name__ == "__main__":
    unittest.main()
