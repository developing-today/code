import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from release_publish_guard import (
    Publish,
    census_belongs_to,
    decide,
    immutable_tag,
    retention_plan,
    simulate,
)

D = lambda c: "sha256:" + c * 64
A, B = Publish("a", 1, D("a")), Publish("b", 2, D("b"))


class T(unittest.TestCase):
    def test_stale_refused(self):
        self.assertEqual(decide(B, A)[0], "refuse")

    def test_newer_publishes(self):
        self.assertEqual(decide(A, B)[0], "publish")

    def test_both_orders_newer_wins(self):
        self.assertIs(simulate(None, [A, B]), B)
        self.assertIs(simulate(None, [B, A]), B)

    def test_same_digest_noop(self):
        self.assertEqual(decide(B, Publish("b", 2, D("b")))[0], "noop")

    def test_same_seq_conflict_refused(self):
        self.assertEqual(decide(B, Publish("b2", 2, D("c")))[0], "refuse")

    def test_rollback_needs_explicit(self):
        self.assertEqual(decide(B, Publish("a", 1, D("a"), "rollback"))[0], "refuse")
        self.assertEqual(
            decide(B, Publish("a", 1, D("a"), "rollback", True))[0], "publish"
        )

    def test_census_and_retention(self):
        self.assertTrue(census_belongs_to(B, D("b")))
        self.assertFalse(census_belongs_to(B, D("a")))
        rels = [Publish(str(i), i, D(str(i))) for i in range(7)]
        plan = retention_plan(rels, rels[-1], keep=5)
        self.assertEqual(len(plan), 2)
        self.assertNotIn(immutable_tag(rels[-1]), plan)

    def test_bad_digest_refused(self):
        self.assertEqual(decide(A, Publish("x", 9, "nope"))[0], "refuse")


if __name__ == "__main__":
    unittest.main()
