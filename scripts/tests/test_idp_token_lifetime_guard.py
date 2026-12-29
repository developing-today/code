import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from idp_token_lifetime_guard import validate_token_policy, check_refresh_presentation

POLICY = {
    "access_token_seconds": 900,
    "refresh_token_seconds": 7 * 86_400,
    "refresh_rotation": True,
    "reuse_revokes_family": True,
    "clock_skew_seconds": 60,
    "pkce_required": True,
}


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(validate_token_policy(POLICY), [])

    def test_long_access_refused(self):
        self.assertTrue(
            validate_token_policy(dict(POLICY, access_token_seconds=86_400))
        )

    def test_long_refresh_refused(self):
        self.assertTrue(
            validate_token_policy(dict(POLICY, refresh_token_seconds=365 * 86_400))
        )

    def test_no_rotation_refused(self):
        self.assertTrue(validate_token_policy(dict(POLICY, refresh_rotation=False)))

    def test_reusable_refresh_refused(self):
        self.assertTrue(
            validate_token_policy(dict(POLICY, refresh_token_reusable=True))
        )

    def test_wide_skew_refused(self):
        self.assertTrue(validate_token_policy(dict(POLICY, clock_skew_seconds=3600)))

    def test_implicit_flow_refused(self):
        self.assertTrue(validate_token_policy(dict(POLICY, implicit_flow_enabled=True)))

    def test_reuse_revokes_family(self):
        ok, f = check_refresh_presentation("a", "b", {"a", "b"})
        self.assertFalse(ok)
        self.assertTrue(f)
        ok, f = check_refresh_presentation("b", "b", {"a", "b"})
        self.assertTrue(ok)
        self.assertEqual(f, [])


if __name__ == "__main__":
    unittest.main()
