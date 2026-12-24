import sys, unittest
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from scale_degradation_policy import (LADDER, LIMIT_KINDS, ScaleError,
                                      compaction_due, degrade,
                                      fanout_plan, limits_inventory)

def inv():
    return {k: {"value": 100, "source": "harness #539"}
            for k in LIMIT_KINDS}

class T(unittest.TestCase):
    def test_measured_inventory(self):
        self.assertEqual(limits_inventory(inv())["entities"], 100)
    def test_guessed_limit_refused(self):
        bad = inv(); bad["members"] = {"value": 10}
        with self.assertRaises(ScaleError):
            limits_inventory(bad)
    def test_missing_limit_refused(self):
        bad = inv(); del bad["programs"]
        with self.assertRaises(ScaleError):
            limits_inventory(bad)
    def test_compaction_on_replay_budget(self):
        self.assertTrue(compaction_due(10000, 0, 1000, 1)["due"])
        self.assertFalse(compaction_due(10000, 9900, 1000, 1)["due"])
    def test_snapshot_ahead_refused(self):
        with self.assertRaises(ScaleError):
            compaction_due(10, 11, 1000, 1)
    def test_slow_member_isolated(self):
        plan = fanout_plan({"a": 10, "b": 9999, "c": 50}, 100)
        self.assertEqual(plan["live"], ["a", "c"])
        self.assertEqual(plan["isolated"], ["b"])
        self.assertEqual(plan["resync"], "snapshot")
    def test_degradation_ladder_order(self):
        self.assertEqual(degrade(0.9)["shed"], [])
        self.assertEqual(degrade(1.2)["shed"], list(LADDER[:1]))
        self.assertEqual(degrade(9.0)["shed"], list(LADDER))
        self.assertNotIn("journal-durability", degrade(99)["shed"])

if __name__ == "__main__":
    unittest.main()
