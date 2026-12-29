import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from flecs_relationship_index import (
    RelationshipError,
    RelationshipIndex,
    check_benchmark_plan,
)


def build(strategy):
    idx = RelationshipIndex(strategy)
    for e in "abcd":
        idx.spawn(e, 1)
    idx.assign("a", 1, "r1")
    idx.assign("b", 1, "r1")
    idx.assign("c", 1, "r2")
    idx.assign("c", 1, "r1")
    return idx


class T(unittest.TestCase):
    def test_strategies_agree_on_oracle(self):
        oracles = [
            build(s).oracle() for s in ("pairs", "field_reverse", "nonfragmenting")
        ]
        self.assertEqual(oracles[0], oracles[1])
        self.assertEqual(oracles[1], oracles[2])
        self.assertEqual(oracles[0]["r2"], [])  # empty group kept

    def test_fragmentation_stats_differ(self):
        idx = build("pairs")
        idx.assign("d", 1, "r2")
        self.assertEqual(idx.stats()["tables"], 2)
        idx2 = build("nonfragmenting")
        idx2.assign("d", 1, "r2")
        self.assertEqual(idx2.stats()["tables"], 1)

    def test_repeated_assignment_idempotent(self):
        idx = build("field_reverse")
        self.assertFalse(idx.assign("a", 1, "r1"))
        self.assertEqual(idx.query("r1"), [("a", 1), ("b", 1), ("c", 1)])

    def test_retired_generation_refused(self):
        idx = build("pairs")
        idx.despawn("a", 1)
        with self.assertRaises(RelationshipError):
            idx.assign("a", 1, "r1")
        with self.assertRaises(RelationshipError):
            idx.spawn("a", 1)
        idx.spawn("a", 2)
        idx.assign("a", 2, "r1")
        self.assertIn(("a", 2), idx.query("r1"))

    def test_unknown_strategy_refused(self):
        with self.assertRaises(RelationshipError):
            RelationshipIndex("magic")

    def test_sound_plan_passes(self):
        plan = {
            "query_lifetimes": ["per_call", "held"],
            "cache_modes": {
                "none": "measured",
                "auto": "measured",
                "all": "unsupported",
            },
            "costs": [
                "cache_create",
                "invalidate",
                "iterate",
                "destroy",
                "update",
                "query",
            ],
            "fixed_tape": True,
            "vary": ["group_cardinality", "churn", "despawn"],
            "strategies": ["pairs", "field_reverse", "nonfragmenting"],
            "oracle_outside_timing": True,
            "recommendation": "field_reverse",
        }
        self.assertEqual(check_benchmark_plan(plan), [])

    def test_unsound_plan_flagged(self):
        findings = check_benchmark_plan({"recommendation": "pairs"})
        self.assertTrue(any("per call" in f for f in findings))
        self.assertTrue(any("cache mode" in f for f in findings))
        self.assertTrue(any("totals" in f for f in findings))


if __name__ == "__main__":
    unittest.main()
