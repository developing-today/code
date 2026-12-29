import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from fair_guest_scheduler_policy import Scheduler, oracle_verdict, starvation_check


class T(unittest.TestCase):
    def test_quantum_cut(self):
        s = Scheduler(quantum=50)
        s.admit("a")
        self.assertEqual(s.serve("a", 9999), 50)

    def test_least_attained_first(self):
        s = Scheduler(quantum=10)
        s.admit("a")
        s.admit("b")
        s.serve("a", 10)
        self.assertEqual(s.next_world(), "b")

    def test_no_starvation_alternation(self):
        s = Scheduler(quantum=10)
        s.admit("spinner")
        s.admit("victim")
        counts = {"spinner": 0, "victim": 0}
        for _ in range(20):
            w = s.next_world()
            s.serve(w, 10**9)
            counts[w] += 1
        self.assertEqual(counts, {"spinner": 10, "victim": 10})
        self.assertEqual(starvation_check(s, counts), [])

    def test_starvation_named(self):
        s = Scheduler(quantum=10)
        s.admit("a")
        s.admit("b")
        self.assertTrue(any("b" in f for f in starvation_check(s, {"a": 3})))

    def test_retire_and_empty(self):
        s = Scheduler(quantum=10)
        s.admit("a")
        s.retire("a")
        self.assertIsNone(s.next_world())
        with self.assertRaises(ValueError):
            s.serve("a", 1)

    def test_oracle_needs_five_reps(self):
        self.assertFalse(oracle_verdict([1.0, 1.0])[0])

    def test_oracle_median_target(self):
        self.assertTrue(oracle_verdict([1.01, 1.05, 1.09, 1.02, 1.03])[0])
        self.assertFalse(oracle_verdict([1.288] * 5)[0])

    def test_fair_share_bound(self):
        s = Scheduler(quantum=100)
        self.assertEqual(s.fair_share_bound(4), 400)


if __name__ == "__main__":
    unittest.main()
