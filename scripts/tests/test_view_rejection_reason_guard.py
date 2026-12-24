import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from view_rejection_reason_guard import evaluate

OK = {
    "event_state": "voided",
    "reason": "voided: concurrent with R",
    "reason_kind": "concurrent",
    "as_of_kind": "frontier",
    "frontier": "seq:42",
}


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(evaluate(OK), [])

    def test_waiting_ok(self):
        self.assertEqual(
            evaluate(
                dict(
                    OK,
                    event_state="waiting",
                    reason="waiting: missing X",
                    reason_kind="missing",
                )
            ),
            [],
        )

    def test_reason_missing(self):
        self.assertIn("rejection-reason-missing", evaluate(dict(OK, reason=None)))

    def test_reason_generic(self):
        self.assertIn("reason-not-explicit", evaluate(dict(OK, reason="error")))

    def test_reason_mismatch(self):
        self.assertIn(
            "reason-state-mismatch", evaluate(dict(OK, reason_kind="missing"))
        )

    def test_as_of_clock(self):
        self.assertIn(
            "as-of-clock-not-frontier", evaluate(dict(OK, as_of_kind="clock"))
        )

    def test_frontier_missing(self):
        self.assertIn("as-of-frontier-missing", evaluate(dict(OK, frontier=None)))

    def test_surface_and_unknown(self):
        self.assertIn(
            "surface-missing-reason",
            evaluate(dict(OK, surfaces_missing_reason=["web"])),
        )
        self.assertIn("unknown-event-state", evaluate(dict(OK, event_state="pending")))


if __name__ == "__main__":
    unittest.main()
