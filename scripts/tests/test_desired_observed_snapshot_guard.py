import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from desired_observed_snapshot_guard import evaluate, OK


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(evaluate(OK), [])

    def test_1(self):
        self.assertIn(
            "observed-unversioned", evaluate(dict(OK, **{"observed_versioned": False}))
        )

    def test_2(self):
        self.assertIn(
            "dirty-cursor-not-resumable",
            evaluate(dict(OK, **{"dirty_cursor_resumable": False})),
        )

    def test_3(self):
        self.assertIn(
            "audit-incomplete", evaluate(dict(OK, **{"full_audit_recorded": False}))
        )

    def test_4(self):
        self.assertIn(
            "stale-snapshot-applied",
            evaluate(dict(OK, **{"stale_snapshot_refused": False})),
        )

    def test_5(self):
        self.assertIn("drift-unnamed", evaluate(dict(OK, **{"drift_named": False})))

    def test_6(self):
        self.assertIn(
            "partial-claimed-complete",
            evaluate(dict(OK, **{"partial_never_complete": False})),
        )

    def test_7(self):
        self.assertIn(
            "cursor-skips-failure",
            evaluate(dict(OK, **{"cursor_advances_past_failure": True})),
        )


if __name__ == "__main__":
    unittest.main()
