import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from ruleset_protection_audit import audit, classify_probe, plan_actions


def rs(name, types, enf="active", refs=("~DEFAULT_BRANCH",)):
    return {
        "name": name,
        "enforcement": enf,
        "conditions": {"ref_name": {"include": list(refs)}},
        "rules": [{"type": t} for t in types],
    }


class T(unittest.TestCase):
    def test_plan_gate_unknown(self):
        self.assertEqual(
            classify_probe(403, "Upgrade to GitHub Pro"), "unknown_plan_gate"
        )

    def test_unknown_no_changes(self):
        self.assertEqual(plan_actions("unknown_plan_gate")["create"], [])

    def test_protected(self):
        self.assertTrue(
            audit([rs("a", ["non_fast_forward"]), rs("b", ["deletion"])])["protected"]
        )

    def test_combined_flagged(self):
        self.assertIn(
            "combined_ruleset_must_be_separate",
            audit([rs("a", ["non_fast_forward", "deletion"])])["findings"],
        )

    def test_inactive_missing(self):
        self.assertEqual(
            audit([rs("a", ["deletion"], enf="disabled")])["missing"],
            ["non_fast_forward", "deletion"],
        )

    def test_wrong_target(self):
        self.assertIn(
            "deletion",
            audit(
                [
                    rs("a", ["non_fast_forward"]),
                    rs("b", ["deletion"], refs=("refs/heads/dev",)),
                ]
            )["missing"],
        )

    def test_create_only_missing_preserves_bypass(self):
        p = plan_actions(
            "readable", [rs("a", ["non_fast_forward"])], bypass_actors=[{"actor_id": 1}]
        )
        self.assertEqual(len(p["create"]), 1)
        self.assertEqual(p["create"][0]["bypass_actors"], [{"actor_id": 1}])
        self.assertTrue(p["create"][0]["preserve_classic_protection"])


if __name__ == "__main__":
    unittest.main()
