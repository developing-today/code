import hashlib, sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from wgps_sync_policy import (
    PromisePipeline,
    SyncPolicyError,
    announce_overlap,
    choose_reconciliation,
    rbsr_round,
)


def commit(i):
    return hashlib.sha256(i.encode()).hexdigest()


class T(unittest.TestCase):
    def test_overlap_reveals_only_overlap(self):
        self.assertEqual(
            announce_overlap(["a", "b"], [commit("b"), commit("z")]), ["b"]
        )
        self.assertEqual(announce_overlap(["a"], [commit("z")]), [])

    def test_crossover_choice(self):
        self.assertEqual(choose_reconciliation(1, 100), "logsync")
        self.assertEqual(choose_reconciliation(10, 100), "rbsr")
        self.assertEqual(choose_reconciliation(0, 0), "none")
        with self.assertRaises(SyncPolicyError):
            choose_reconciliation(5, 4)

    def test_rbsr_round_bound_and_ranges(self):
        self.assertTrue(rbsr_round(1, [])["done"])
        with self.assertRaises(SyncPolicyError):
            rbsr_round(99, [("a", "b")])
        with self.assertRaises(SyncPolicyError):
            rbsr_round(1, [("b", "a")])

    def test_pipelining_before_resolution(self):
        p = PromisePipeline()
        p.declare("p1")
        p.declare("p2", waits_on=["p1"])
        p.resolve("p1")
        p.resolve("p2")

    def test_cycle_refused(self):
        p = PromisePipeline()
        with self.assertRaises(SyncPolicyError):
            p.declare("p1", waits_on=["p1"])

    def test_duplicate_and_unknown_refused(self):
        p = PromisePipeline()
        p.declare("p1")
        with self.assertRaises(SyncPolicyError):
            p.declare("p1")
        with self.assertRaises(SyncPolicyError):
            p.resolve("nope")

    def test_outstanding_cap(self):
        p = PromisePipeline()
        for i in range(256):
            p.declare(f"p{i}")
        with self.assertRaises(SyncPolicyError):
            p.declare("one-too-many")


if __name__ == "__main__":
    unittest.main()
