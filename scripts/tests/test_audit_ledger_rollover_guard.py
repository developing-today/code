import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from audit_ledger_rollover_guard import evaluate

OK = {
    "issue": 1,
    "comment_count": 100,
    "comment_ceiling": 2500,
    "continuation_issue": None,
    "last_sequence": 40,
    "next_sequence": 41,
}


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(evaluate(OK), [])

    def test_unknown_ceiling(self):
        self.assertIn("ceiling-unknown", evaluate(dict(OK, comment_ceiling=None)))

    def test_rollover_not_started(self):
        self.assertIn("rollover-not-started", evaluate(dict(OK, comment_count=2491)))

    def test_past_ceiling(self):
        f = evaluate(
            dict(
                OK, comment_count=2501, continuation_issue=2, continuation_backlink=True
            )
        )
        self.assertIn("entries-past-ceiling", f)

    def test_backlink_missing(self):
        f = evaluate(dict(OK, comment_count=2495, continuation_issue=2))
        self.assertIn("continuation-backlink-missing", f)

    def test_continuation_self(self):
        f = evaluate(dict(OK, continuation_issue=1, continuation_backlink=True))
        self.assertIn("continuation-is-self", f)

    def test_sequence_gap_and_duplicate(self):
        self.assertIn("sequence-gap", evaluate(dict(OK, next_sequence=43)))
        self.assertIn("sequence-duplicate", evaluate(dict(OK, next_sequence=40)))

    def test_orphans(self):
        self.assertIn("orphan-entries", evaluate(dict(OK, orphan_entries=3)))


if __name__ == "__main__":
    unittest.main()
