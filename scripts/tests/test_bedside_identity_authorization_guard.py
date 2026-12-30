import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from bedside_identity_authorization_guard import check_identity_policy, decide

OK = {
    k: True
    for k in (
        "default_deny",
        "equal_priority_deny",
        "nonmember_no_inference",
        "logout_clears_caches",
        "unicode_validation",
    )
}


class T(unittest.TestCase):
    def test_clean(self):
        self.assertEqual(check_identity_policy(OK), [])

    def test_default_deny(self):
        self.assertEqual(decide([]), "deny")

    def test_equal_priority_deny(self):
        self.assertEqual(
            decide(
                [{"effect": "allow", "priority": 1}, {"effect": "deny", "priority": 1}]
            ),
            "deny",
        )

    def test_higher_allow_wins(self):
        self.assertEqual(
            decide(
                [{"effect": "deny", "priority": 1}, {"effect": "allow", "priority": 2}]
            ),
            "allow",
        )

    def test_browser_uuid_auth(self):
        self.assertIn(
            "browser-uuid-authenticates",
            check_identity_policy(dict(OK, browser_uuid_authenticates=True)),
        )

    def test_editor_elevates(self):
        self.assertIn(
            "editor-elevates-priority",
            check_identity_policy(dict(OK, editor_can_elevate_priority=True)),
        )

    def test_expired_invitation(self):
        self.assertIn(
            "expired-invitation-accepted",
            check_identity_policy(
                dict(OK, invitations=[{"expired": True, "accepted": True}])
            ),
        )

    def test_move_broadens(self):
        self.assertIn(
            "move-broadens-visibility",
            check_identity_policy(
                dict(OK, moves=[{"before": "private", "after": "open"}])
            ),
        )


if __name__ == "__main__":
    unittest.main()
