import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from hydration_migration_rollback_guard import evaluate

OK = {
    "migrated": True,
    "migration_version": "v3",
    "rollback_rehearsed": True,
    "rolled_back": True,
    "rollback_preserves_data": True,
    "hosted": True,
    "hosted_parity_verified": True,
    "perf_budget_ms": 2000,
    "perf_observed_ms": 900,
    "over_budget_flagged": False,
    "cursor_downgraded": True,
    "downgrade_handled": True,
    "migration_claimed_done": True,
    "migration_evidence": "run-1",
}


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(evaluate(OK), [])

    def test_0(self):
        self.assertIn(
            "migration-unversioned", evaluate(dict(OK, **{"migration_version": None}))
        )

    def test_1(self):
        self.assertIn(
            "rollback-unrehearsed", evaluate(dict(OK, **{"rollback_rehearsed": False}))
        )

    def test_2(self):
        self.assertIn(
            "rollback-loses-data",
            evaluate(dict(OK, **{"rollback_preserves_data": False})),
        )

    def test_3(self):
        self.assertIn(
            "hosted-parity-unverified",
            evaluate(dict(OK, **{"hosted_parity_verified": False})),
        )

    def test_4(self):
        self.assertIn(
            "perf-budget-missing", evaluate(dict(OK, **{"perf_budget_ms": None}))
        )

    def test_5(self):
        self.assertIn(
            "perf-over-budget-unflagged",
            evaluate(dict(OK, **{"perf_observed_ms": 5000})),
        )

    def test_6(self):
        self.assertIn(
            "cursor-downgrade-unhandled",
            evaluate(dict(OK, **{"downgrade_handled": False})),
        )

    def test_7(self):
        self.assertIn(
            "migration-without-evidence",
            evaluate(dict(OK, **{"migration_evidence": None})),
        )


if __name__ == "__main__":
    unittest.main()
