import os, sys, unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from needs_drew_incident_close_guard import evaluate


class T(unittest.TestCase):
    B = {
        "key": "needs-drew:x",
        "answered": True,
        "incident_status": "closed",
        "closed_at": "t",
    }

    def test_ok(self):
        self.assertEqual(evaluate(self.B), [])

    def test_open_after_answer(self):
        self.assertTrue(evaluate({**self.B, "incident_status": "open"}))

    def test_cancelled_open(self):
        self.assertTrue(
            evaluate(
                {
                    "key": "needs-drew:x",
                    "task_cancelled": True,
                    "incident_status": "open",
                }
            )
        )

    def test_closed_early(self):
        self.assertTrue(
            evaluate(
                {"key": "needs-drew:x", "incident_status": "closed", "closed_at": "t"}
            )
        )

    def test_no_closed_at(self):
        self.assertTrue(evaluate({**self.B, "closed_at": None}))

    def test_push_after(self):
        self.assertTrue(evaluate({**self.B, "push_after_answer": True}))

    def test_duplicate(self):
        self.assertTrue(evaluate({**self.B, "duplicate_open_incidents": 2}))

    def test_bad_key(self):
        self.assertTrue(evaluate({**self.B, "key": "other:x"}))


if __name__ == "__main__":
    unittest.main()
