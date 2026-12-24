import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from offline_merge_determinism import (DeterminismError, OfflineStore,
                                       Op, lint_handler_source)


class OfflineMergeDeterminismTests(unittest.TestCase):
    def test_deterministic_replay_regardless_of_arrival(self):
        a = Op("a1", "alice", 1, "title", "draft")
        b = Op("b1", "bob", 1, "title", "final")
        for order in ((a, b), (b, a)):
            store = OfflineStore()
            for op in order:
                store.apply(op)
            self.assertEqual(store.tentative_view(),
                             {"title": "final"})

    def test_tentative_never_served_as_committed(self):
        store = OfflineStore()
        store.apply(Op("a1", "alice", 1, "k", "v"))
        self.assertEqual(store.committed_view(), {})
        self.assertEqual(store.tentative_view(), {"k": "v"})
        self.assertEqual(store.tentative_op_ids(), ["a1"])

    def test_watermark_commits_prefix_only(self):
        store = OfflineStore()
        store.apply(Op("a1", "alice", 1, "k", "one"))
        store.apply(Op("a2", "alice", 2, "k", "two"))
        store.advance_watermark("a1")
        self.assertEqual(store.committed_view(), {"k": "one"})
        self.assertEqual(store.tentative_view(), {"k": "two"})
        self.assertEqual(store.tentative_op_ids(), ["a2"])

    def test_watermark_must_not_regress_or_commit_unknown(self):
        store = OfflineStore()
        store.apply(Op("a1", "alice", 1, "k", "one"))
        store.apply(Op("a2", "alice", 2, "k", "two"))
        store.advance_watermark("a2")
        with self.assertRaises(DeterminismError):
            store.advance_watermark("a1")
        with self.assertRaises(DeterminismError):
            store.advance_watermark("nope")

    def test_redelivery_idempotent_conflict_refused(self):
        store = OfflineStore()
        op = Op("a1", "alice", 1, "k", "v")
        self.assertTrue(store.apply(op))
        self.assertFalse(store.apply(op))
        with self.assertRaises(DeterminismError):
            store.apply(Op("a1", "alice", 1, "k", "other"))

    def test_bad_lamport_rejected(self):
        store = OfflineStore()
        for bad in (-1, True, "1"):
            with self.assertRaises(DeterminismError, msg=str(bad)):
                store.apply(Op("x", "alice", bad, "k", "v"))

    def test_handler_lint_flags_nondeterminism(self):
        src = ("fn merge(state, op) {\n"
               "  let t = SystemTime::now();\n"
               "  let r = rand::random::<u64>();\n"
               "  let f = std::fs::read(path);\n"
               "}\n")
        self.assertEqual(len(lint_handler_source(src)), 3)
        self.assertEqual(
            len(lint_handler_source("const t = Date.now();")), 1)
        self.assertEqual(
            len(lint_handler_source("x = random.random()")), 1)

    def test_pure_handler_clean(self):
        src = "fn merge(state, op) { state.apply(op.payload) }"
        self.assertEqual(lint_handler_source(src), [])


if __name__ == "__main__":
    unittest.main()
