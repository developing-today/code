import sys, unittest

sys.path.insert(0, "scripts")
from queue_sampling import Item, pick, weight, distribution


class T(unittest.TestCase):
    def test_empty_and_unready(self):
        self.assertIsNone(pick([], seed=1))
        self.assertIsNone(pick([Item(1, "high", ready=False)], seed=1))

    def test_deterministic(self):
        pool = [Item(1, "high"), Item(2, "normal"), Item(3, "low")]
        self.assertEqual(pick(pool, seed=42), pick(pool, seed=42))

    def test_starved_oldest_wins(self):
        pool = [Item(1, "critical"), Item(2, "low", age_h=100)]
        self.assertEqual(pick(pool, seed=1), 2)

    def test_duplicate_ids_refused(self):
        with self.assertRaises(ValueError):
            pick([Item(1, "high"), Item(1, "low")], seed=1)

    def test_unknown_band_refused(self):
        with self.assertRaises(ValueError):
            weight(Item(1, "urgent"))

    def test_age_boost_capped(self):
        self.assertEqual(weight(Item(1, "low", age_h=10000)), 9.0)

    def test_high_beats_low_in_share(self):
        d = distribution([Item(1, "high"), Item(2, "low")], draws=2000)
        self.assertGreater(d["high"], d["low"])
        self.assertGreater(d["low"], 0.0)  # exploration keeps low moving

    def test_critical_dominates_normal(self):
        d = distribution([Item(1, "critical"), Item(2, "normal")], draws=2000)
        self.assertGreater(d["critical"], 0.7)


if __name__ == "__main__":
    unittest.main()
