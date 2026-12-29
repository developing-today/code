import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from backup_plan_gate import FLEET_REPOS, classify_fork, evaluate_plan

PARTIAL = [r for r in FLEET_REPOS if "openchamber" not in r]


class T(unittest.TestCase):
    def test_full_plan_publishes(self):
        action, pub, probs = evaluate_plan(list(FLEET_REPOS), [])
        self.assertEqual(action, "publish")
        self.assertEqual(len(pub), 4)
        self.assertEqual(probs, [])

    def test_pending_giant_publishes_rest(self):
        action, pub, probs = evaluate_plan(
            PARTIAL, ["developing-today-forks/openchamber"]
        )
        self.assertEqual(action, "publish-partial")
        self.assertEqual(len(pub), 3)
        self.assertTrue(probs)

    def test_unexplained_missing_refuses(self):
        self.assertEqual(evaluate_plan(PARTIAL, [])[0], "refuse")

    def test_duplicate_flagged(self):
        _, _, probs = evaluate_plan(list(FLEET_REPOS) + [FLEET_REPOS[0]], [])
        self.assertTrue(any("duplicate" in p for p in probs))

    def test_under_cap_planned(self):
        self.assertEqual(classify_fork(160), "planned")

    def test_giant_pending(self):
        self.assertEqual(classify_fork(535), "pending-review")

    def test_exception_needs_approver(self):
        self.assertEqual(classify_fork(535, {}), "pending-review")
        self.assertEqual(
            classify_fork(535, {"approver": "drewry"}), "planned-by-exception"
        )


if __name__ == "__main__":
    unittest.main()
