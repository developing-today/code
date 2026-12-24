import os, sys, unittest

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
from credits_balance_probe_guard import evaluate


def probe(**kw):
    base = {
        "account": "a",
        "door_account": "a",
        "balance": 500,
        "checked_at": 1000,
        "generation_ok": True,
    }
    base.update(kw)
    return base


def codes(p, now=2000):
    return {f["code"] for f in evaluate(p, now=now)}


class T(unittest.TestCase):
    def test_clean(self):
        self.assertEqual(evaluate(probe(), now=2000), [])

    def test_unknown_balance(self):
        self.assertEqual(codes(probe(balance=None)), {"balance-unknown"})

    def test_stale_balance(self):
        self.assertEqual(codes(probe(), now=1000 + 90000), {"balance-stale"})

    def test_account_mismatch(self):
        self.assertEqual(codes(probe(account="b")), {"probe-account-mismatch"})

    def test_empty_with_generation_claim(self):
        self.assertEqual(
            codes(probe(balance=0)),
            {"generation-claimed-without-credits", "empty-balance-no-owner-action"},
        )

    def test_empty_with_owner_action(self):
        p = probe(
            balance=0,
            generation_ok=False,
            owner_action="top up",
            owner_action_expires_at=99999,
        )
        self.assertEqual(evaluate(p, now=2000), [])

    def test_low_balance_no_owner_action(self):
        self.assertEqual(codes(probe(balance=5)), {"low-balance-no-owner-action"})

    def test_owner_action_expired(self):
        p = probe(balance=5, owner_action="top up", owner_action_expires_at=1500)
        self.assertEqual(codes(p), {"owner-action-expired"})

    def test_generation_failing_despite_balance(self):
        self.assertEqual(
            codes(probe(generation_ok=False)), {"generation-failing-despite-balance"}
        )


if __name__ == "__main__":
    unittest.main()
