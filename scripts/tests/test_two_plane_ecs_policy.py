import sys, unittest
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from two_plane_ecs_policy import (GroupCommitBatch, PlaneError,
    backpressure, classify_event, handoff_authority,
    persistence_decision, snapshot_plan, validate_tick_plan)

class T(unittest.TestCase):
    def test_tick_plan_bounds(self):
        self.assertEqual(validate_tick_plan(60, (60, 10, 1))["tiers_hz"],
                         [60, 10, 1])
        with self.assertRaises(PlaneError):
            validate_tick_plan(120, (60,))
        with self.assertRaises(PlaneError):
            validate_tick_plan(30, (60,))
        with self.assertRaises(PlaneError):
            validate_tick_plan(60, (30,))
    def test_causal_batches_derived_async(self):
        self.assertEqual(classify_event("zone-handoff"), "causal")
        d = persistence_decision("intent-committed")
        self.assertEqual(d["mode"], "group-commit-batch")
        self.assertFalse(d["blocks_tick"])
        self.assertEqual(persistence_decision("telemetry")["plane"],
                         "async")
    def test_per_intent_fsync_refused(self):
        with self.assertRaises(PlaneError):
            persistence_decision("intent-committed",
                                 per_intent_fsync=True)
    def test_group_commit_ack_only_after_commit(self):
        b = GroupCommitBatch(2, 50)
        self.assertFalse(b.add("intent-committed", "e1")["flush_due"])
        self.assertTrue(b.add("cap-grant", "e2")["flush_due"])
        out = b.commit(False)
        self.assertEqual(out["acked"], [])
        self.assertEqual(out["failed"], ["e1", "e2"])
        b.add("session-join", "e3")
        self.assertEqual(b.commit(True)["acked"], ["e3"])
    def test_derived_never_enters_batch(self):
        b = GroupCommitBatch(2, 50)
        with self.assertRaises(PlaneError):
            b.add("presence", "e1")
        with self.assertRaises(PlaneError):
            classify_event("mystery")
    def test_snapshot_monotonic_async(self):
        s = snapshot_plan(["b", "a", "a"], 3, 2)
        self.assertEqual(s["chunks"], ["a", "b"])
        self.assertFalse(s["blocks_tick"])
        with self.assertRaises(PlaneError):
            snapshot_plan([], 2, 2)
    def test_backpressure_sheds_derived_never_causal(self):
        self.assertEqual(backpressure({"causal": 5, "derived": 5}, 10)
                         ["action"], "admit")
        out = backpressure({"causal": 8, "derived": 8}, 10)
        self.assertEqual((out["action"], out["shed_derived"]),
                         ("shed-derived", 6))
        out = backpressure({"causal": 11, "derived": 3}, 10)
        self.assertEqual(out["action"], "pause-admission")
    def test_handoff_single_authority(self):
        self.assertEqual(handoff_authority("a", "b", False)["authority"],
                         "a")
        out = handoff_authority("a", "b", True)
        self.assertEqual(out["authority"], "b")
        self.assertFalse(out["dual_authority"])

if __name__ == "__main__":
    unittest.main()
