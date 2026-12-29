import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from dense_slot_export import (
    ExportError,
    Replay,
    cadence_plan,
    dense_export,
    exports_agree,
    keep_existing_path,
    sorted_export,
)

ROWS = [
    {"id": "b", "slot": 2, "generation": 1, "x": 3, "y": 4},
    {"id": "a", "slot": 0, "generation": 2, "x": 1, "y": 2},
]
LIVE = {"a": 2, "b": 1}


class T(unittest.TestCase):
    def test_dense_and_sorted_agree(self):
        self.assertTrue(exports_agree(ROWS, LIVE, 4))
        buf, acct = dense_export(ROWS, LIVE, 4)
        self.assertEqual(buf[0]["id"], "a")
        self.assertIsNone(buf[1])
        self.assertEqual(acct["wasted_slots"], 2)
        self.assertGreater(acct["scratch_bytes"], 0)

    def test_scratch_reuse_accounted(self):
        _, acct = dense_export(ROWS, LIVE, 4, reuse_scratch=True)
        self.assertEqual(acct["scratch_bytes"], 0)

    def test_duplicate_slot_refused(self):
        bad = [dict(ROWS[0]), dict(ROWS[1], slot=2)]
        with self.assertRaises(ExportError):
            dense_export(bad, LIVE, 4)

    def test_missing_and_retired_refused(self):
        with self.assertRaises(ExportError):
            sorted_export(ROWS[:1], LIVE)
        with self.assertRaises(ExportError):
            sorted_export(ROWS, {"a": 3, "b": 1})

    def test_cadence_stale_bound(self):
        self.assertEqual(cadence_plan(8, 16)["worst_stale_ms"], 112)
        with self.assertRaises(ExportError):
            cadence_plan(3, 16)

    def test_replay_gap_and_repeat(self):
        r = Replay(10, ROWS, LIVE)
        act = {"kind": "replace", "id": "a", "x": 9, "y": 9, "tick": 11}
        self.assertTrue(r.apply(1, act))
        self.assertFalse(r.apply(1, act))  # repeat: no dup generation
        self.assertEqual(r.live["a"], 3)
        with self.assertRaises(ExportError):
            r.apply(3, {"kind": "move", "id": "b", "x": 0, "y": 0})

    def test_incomplete_replacement_preserves_checkpoint_for_retry(self):
        replay = Replay(10, ROWS, LIVE)
        initial = replay.snapshot()
        action = {"kind": "replace", "id": "a", "generation": 3, "x": 9, "tick": 11}

        with self.assertRaisesRegex(ExportError, "replacement missing field 'y'"):
            replay.apply(1, action)

        self.assertEqual(replay.snapshot(), initial)
        self.assertEqual(replay.live, LIVE)
        self.assertEqual(replay.next_seq, 1)
        self.assertEqual(replay.tick, 10)

        retry = dict(action, y=8)
        self.assertTrue(replay.apply(1, retry))
        self.assertFalse(replay.apply(1, retry))
        self.assertEqual(replay.live["a"], 3)
        self.assertEqual(replay.snapshot()[0], dict(ROWS[1], generation=3, x=9, y=8))
        self.assertEqual(replay.tick, 11)

    def test_keep_existing_when_overlap_or_unbounded(self):
        self.assertTrue(keep_existing_path((10, 20), (15, 25)))
        self.assertTrue(keep_existing_path((10, 20), (1, 5), replay_bounded=False))
        self.assertFalse(keep_existing_path((10, 20), (1, 5)))


if __name__ == "__main__":
    unittest.main()
