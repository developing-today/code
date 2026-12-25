import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from pm_dispatch_idempotency_guard import validate_attempts


def att(task=1, key="k1", session="s1", outcome="created", **kw):
    d = {
        "task_id": task,
        "idempotency_key": key,
        "session_id": session,
        "outcome": outcome,
    }
    d.update(kw)
    return d


class T(unittest.TestCase):
    def test_good_replay(self):
        self.assertEqual(validate_attempts([att(), att(outcome="replayed")]), [])

    def test_empty(self):
        self.assertTrue(validate_attempts([]))

    def test_missing_key(self):
        self.assertTrue(
            any(
                "without idempotency key" in x
                for x in validate_attempts([att(key=" ")])
            )
        )

    def test_key_reused_across_tasks(self):
        e = validate_attempts([att(), att(task=2, session="s2")])
        self.assertTrue(any("reused across tasks" in x for x in e))

    def test_replay_different_session(self):
        e = validate_attempts([att(), att(session="s2", outcome="replayed")])
        self.assertTrue(any("not original" in x for x in e))

    def test_duplicate_sessions_same_task(self):
        e = validate_attempts([att(), att(key="k2", session="s2")])
        self.assertTrue(any("duplicate sessions" in x for x in e))

    def test_created_without_session_and_failed_with(self):
        self.assertTrue(
            any("created without" in x for x in validate_attempts([att(session=None)]))
        )
        e = validate_attempts([att(outcome="failed_before_create")])
        self.assertTrue(any("yet has session" in x for x in e))

    def test_ambiguous_needs_reconcile(self):
        e = validate_attempts([att(session=None, outcome="failed_unknown")])
        self.assertTrue(any("not reconciled" in x for x in e))
        self.assertEqual(
            validate_attempts(
                [att(session=None, outcome="failed_unknown", reconcile_by_key=True)]
            ),
            [],
        )


if __name__ == "__main__":
    unittest.main()
