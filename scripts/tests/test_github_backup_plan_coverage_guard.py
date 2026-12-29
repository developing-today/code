import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from github_backup_plan_coverage_guard import FLEET_REPOS, Plan, evaluate


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(
            evaluate(
                Plan(frozenset(FLEET_REPOS), frozenset(), frozenset(FLEET_REPOS), 1.0)
            ),
            [],
        )

    def test_missing(self):
        self.assertTrue(
            any(
                "openchamber" in x
                for x in evaluate(
                    Plan(frozenset(FLEET_REPOS[:3]), frozenset(), frozenset(), 1.0)
                )
            )
        )

    def test_mirror(self):
        self.assertTrue(
            any(
                x.startswith("mirror-without")
                for x in evaluate(
                    Plan(
                        frozenset(FLEET_REPOS[:3]),
                        frozenset(),
                        frozenset(FLEET_REPOS),
                        1.0,
                    )
                )
            )
        )

    def test_excluded_ok(self):
        self.assertEqual(
            evaluate(
                Plan(
                    frozenset(FLEET_REPOS[:3]),
                    frozenset([FLEET_REPOS[3]]),
                    frozenset(),
                    1.0,
                )
            ),
            [],
        )

    def test_both(self):
        self.assertTrue(
            any(
                "both-planned" in x
                for x in evaluate(
                    Plan(
                        frozenset(FLEET_REPOS),
                        frozenset([FLEET_REPOS[0]]),
                        frozenset(),
                        1.0,
                    )
                )
            )
        )

    def test_stale(self):
        self.assertIn(
            "plan-stale",
            evaluate(Plan(frozenset(FLEET_REPOS), frozenset(), frozenset(), 30.0)),
        )

    def test_age_unknown(self):
        self.assertIn(
            "plan-age-unknown",
            evaluate(Plan(frozenset(FLEET_REPOS), frozenset(), frozenset(), None)),
        )

    def test_empty(self):
        self.assertEqual(
            len(
                [
                    x
                    for x in evaluate(Plan(frozenset(), frozenset(), frozenset(), 1.0))
                    if "missing" in x
                ]
            ),
            4,
        )


if __name__ == "__main__":
    unittest.main()
