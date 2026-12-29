import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from roc_tier_exception_expiry_guard import check_exceptions

PKGS = {"cards": {"tier": "pure", "imports": [{"name": "net", "tier": "host"}]}}
EXC = {
    "package": "cards",
    "import": "net",
    "owner": "felix",
    "reason": "bridge",
    "expires_day": 200,
}


class T(unittest.TestCase):
    def test_valid_exception_covers(self):
        self.assertEqual(check_exceptions(PKGS, [EXC], 100), [])

    def test_no_exception_violation(self):
        self.assertIn("tier-violation:cards:net", check_exceptions(PKGS, [], 100))

    def test_expired_exception_still_violation(self):
        f = check_exceptions(PKGS, [EXC], 300)
        self.assertIn("expired-exception:cards:net", f)
        self.assertIn("tier-violation:cards:net", f)

    def test_overbroad_named(self):
        f = check_exceptions(PKGS, [{**EXC, "import": "*"}], 100)
        self.assertIn("overbroad-exception:cards:*", f)

    def test_missing_owner_reason_expiry(self):
        f = check_exceptions(
            PKGS, [dict(EXC, owner="", reason="", expires_day=None)], 100
        )
        for want in (
            "missing-owner-exception:cards:net",
            "missing-reason-exception:cards:net",
            "missing-expiry-exception:cards:net",
        ):
            self.assertIn(want, f)

    def test_unused_named(self):
        pkgs = {"cards": {"tier": "pure", "imports": []}}
        self.assertIn("unused-exception:cards:net", check_exceptions(pkgs, [EXC], 100))

    def test_duplicate_named(self):
        self.assertIn(
            "duplicate-exception:cards:net", check_exceptions(PKGS, [EXC, EXC], 100)
        )

    def test_unknown_tier_and_clean_pure(self):
        pkgs = {
            "x": {"tier": "weird", "imports": []},
            "y": {"tier": "pure", "imports": [{"name": "z", "tier": "pure"}]},
        }
        self.assertEqual(check_exceptions(pkgs, [], 100), ["unknown-tier:x:weird"])


if __name__ == "__main__":
    unittest.main()
