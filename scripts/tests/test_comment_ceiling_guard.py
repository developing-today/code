import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from comment_ceiling_guard import evaluate  # noqa: E402

BASE = {
    "comment_count": 10,
    "continuation_issue": None,
    "continuation_comment_count": None,
    "umbrella_linked": False,
    "duplicate_receipt": False,
    "commenting_disabled": False,
}


class TestCommentCeilingGuard(unittest.TestCase):
    def test_healthy(self):
        self.assertEqual(evaluate(BASE), [])

    def test_ceiling_no_continuation(self):
        self.assertEqual(
            evaluate({**BASE, "comment_count": 2500}),
            ["ceiling-reached-no-continuation"],
        )

    def test_approaching_warns_before_block(self):
        self.assertEqual(
            evaluate({**BASE, "comment_count": 2400}),
            ["approaching-ceiling-no-continuation"],
        )

    def test_continuation_with_capacity_ok(self):
        state = {
            **BASE,
            "comment_count": 2500,
            "continuation_issue": 26732,
            "continuation_comment_count": 12,
            "umbrella_linked": True,
        }
        self.assertEqual(evaluate(state), [])

    def test_continuation_also_at_ceiling(self):
        state = {
            **BASE,
            "comment_count": 2500,
            "continuation_issue": 1,
            "continuation_comment_count": 2501,
            "umbrella_linked": True,
        }
        self.assertIn("continuation-also-at-ceiling", evaluate(state))

    def test_continuation_must_be_linked(self):
        state = {
            **BASE,
            "comment_count": 2500,
            "continuation_issue": 1,
            "continuation_comment_count": 0,
            "umbrella_linked": False,
        }
        self.assertIn("continuation-not-linked-from-umbrella", evaluate(state))

    def test_duplicate_receipt(self):
        self.assertIn(
            "duplicate-receipt", evaluate({**BASE, "duplicate_receipt": True})
        )

    def test_malformed_and_disabled_below_ceiling(self):
        self.assertEqual(
            evaluate({**BASE, "comment_count": -1}), ["malformed-comment-count"]
        )
        self.assertIn(
            "commenting-disabled-below-ceiling",
            evaluate({**BASE, "commenting_disabled": True}),
        )


if __name__ == "__main__":
    unittest.main()
