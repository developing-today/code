import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from content_authorization_position_guard import evaluate

OK = {
    "content_frontier": "seq:42",
    "policy_age_seconds": 10,
    "policy_max_age_seconds": 60,
    "serving_rules_current": True,
    "authorization_position": "policy:7",
    "historical_read": True,
    "current_authorization_checked": True,
}


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(evaluate(OK), [])

    def test_frontier_missing(self):
        self.assertIn(
            "content-frontier-missing", evaluate(dict(OK, content_frontier=None))
        )

    def test_policy_stale(self):
        self.assertIn("policy-view-stale", evaluate(dict(OK, policy_age_seconds=3600)))

    def test_policy_unknown(self):
        self.assertIn("policy-view-stale", evaluate(dict(OK, policy_age_seconds=None)))

    def test_serving_stale(self):
        self.assertIn(
            "serving-rules-stale", evaluate(dict(OK, serving_rules_current=False))
        )

    def test_cursor_removal(self):
        self.assertIn(
            "cursor-discloses-after-removal",
            evaluate(
                dict(
                    OK,
                    cursor_before_removal=True,
                    removal_learned=True,
                    disclosed_next_page=True,
                )
            ),
        )

    def test_cursor_no_disclose_ok(self):
        self.assertEqual(
            evaluate(
                dict(
                    OK,
                    cursor_before_removal=True,
                    removal_learned=True,
                    disclosed_next_page=False,
                )
            ),
            [],
        )

    def test_conflated_and_no_current_auth(self):
        self.assertIn(
            "authorization-position-conflated",
            evaluate(dict(OK, authorization_position="seq:42")),
        )
        self.assertIn(
            "historical-read-without-current-auth",
            evaluate(dict(OK, current_authorization_checked=False)),
        )


if __name__ == "__main__":
    unittest.main()
