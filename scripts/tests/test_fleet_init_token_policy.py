import sys, unittest
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from fleet_init_token_policy import (
    TokenError, redeem, revoke, validate_issue)

REQ = {"scopes": ["enrollment", "broker_token"],
       "lifetime_seconds": 600, "node": "node-1",
       "single_use": True}

class T(unittest.TestCase):
    def test_issue_bounds(self):
        t = validate_issue(REQ, now=1000)
        self.assertEqual(t["expires_at"], 1600)
        self.assertEqual(t["state"], "issued")
    def test_issue_refusals(self):
        for bad in ({**REQ, "scopes": ["root"]},
                    {**REQ, "scopes": []},
                    {**REQ, "lifetime_seconds": 86400},
                    {**REQ, "single_use": False},
                    {**REQ, "node": " "}):
            with self.assertRaises(TokenError):
                validate_issue(bad, now=0)
    def test_redeem_once(self):
        t = validate_issue(REQ, now=1000)
        g = redeem(t, "node-1", ["enrollment"], now=1100)
        self.assertTrue(g["granted"])
        replay = redeem({**t, "state": "redeemed"}, "node-1",
                        ["enrollment"], now=1101)
        self.assertFalse(replay["granted"])
    def test_expired_refused(self):
        t = validate_issue(REQ, now=1000)
        g = redeem(t, "node-1", ["enrollment"], now=1600)
        self.assertFalse(g["granted"])
        self.assertEqual(g["state"], "expired")
    def test_node_mismatch_refused(self):
        t = validate_issue(REQ, now=1000)
        self.assertFalse(redeem(t, "node-2", ["enrollment"],
                                now=1100)["granted"])
    def test_scope_widening_refused_wholly(self):
        t = validate_issue(REQ, now=1000)
        g = redeem(t, "node-1", ["enrollment", "store_access"],
                   now=1100)
        self.assertFalse(g["granted"])
        self.assertIn("widening", g["reason"])
    def test_revoke_rules(self):
        t = validate_issue(REQ, now=1000)
        self.assertEqual(revoke(t)["state"], "revoked")
        with self.assertRaises(TokenError):
            revoke({**t, "state": "redeemed"})

if __name__ == "__main__":
    unittest.main()
