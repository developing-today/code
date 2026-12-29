import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from fork_upkeep_gap_guard import evaluate, OK


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(evaluate(OK), [])

    def test_1(self):
        self.assertIn(
            "openchamber-upstream-unmerged",
            evaluate(dict(OK, **{"openchamber_upstream_merged": False})),
        )

    def test_2(self):
        self.assertIn(
            "forks-not-build-green", evaluate(dict(OK, **{"both_build_green": False}))
        )

    def test_3(self):
        self.assertIn(
            "fleet-config-unverified",
            evaluate(dict(OK, **{"fleet_config_routing_verified": False})),
        )

    def test_4(self):
        self.assertIn(
            "no-per-fork-gap-list", evaluate(dict(OK, **{"gap_list_per_fork": False}))
        )

    def test_5(self):
        self.assertIn(
            "removed-verdict-not-per-feature",
            evaluate(dict(OK, **{"removed_feature_verdict_per_feature": False})),
        )

    def test_6(self):
        self.assertIn(
            "removed-features-bulk-verdict",
            evaluate(dict(OK, **{"removed_features_bulk_verdict": True})),
        )

    def test_7(self):
        self.assertIn(
            "mobile-gap-unassessed",
            evaluate(dict(OK, **{"mobile_feature_gap_assessed": False})),
        )


if __name__ == "__main__":
    unittest.main()
