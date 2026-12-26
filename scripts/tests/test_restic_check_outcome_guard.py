import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from restic_check_outcome_guard import ResticCheck, validate


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([ResticCheck("db")]), [])

    def test_pass_no_snapshot(self):
        self.assertTrue(validate([ResticCheck("db", snapshot_id="")]))

    def test_stale_pass(self):
        self.assertTrue(validate([ResticCheck("db", age_hours=96)]))

    def test_unnamed_failure(self):
        self.assertTrue(
            validate([ResticCheck("db", exit_code=1, reported_healthy=False)])
        )

    def test_named_failure_ok(self):
        self.assertEqual(
            validate(
                [
                    ResticCheck(
                        "db", exit_code=1, failure_kind="lock", reported_healthy=False
                    )
                ]
            ),
            [],
        )

    def test_repeat_no_escalation(self):
        self.assertTrue(
            validate(
                [
                    ResticCheck(
                        "db",
                        exit_code=1,
                        failure_kind="network",
                        consecutive_same_failures=3,
                        reported_healthy=False,
                    )
                ]
            )
        )

    def test_prune_after_failure(self):
        self.assertTrue(
            validate(
                [
                    ResticCheck(
                        "db",
                        exit_code=1,
                        failure_kind="timeout",
                        prune_ran=True,
                        reported_healthy=False,
                    )
                ]
            )
        )

    def test_false_healthy_and_duplicate(self):
        self.assertTrue(validate([ResticCheck("db", exit_code=1, failure_kind="lock")]))
        self.assertTrue(validate([ResticCheck("db"), ResticCheck("db")]))


if __name__ == "__main__":
    unittest.main()
