"""Maglev lookup-table property tests (#25956)."""
import importlib.util
import sys
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "maglev_table.py"
spec = importlib.util.spec_from_file_location("maglev_table", SCRIPT)
mod = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = mod
spec.loader.exec_module(mod)

BACKENDS = [f"backend-{i}" for i in range(7)]


class MaglevTableTest(unittest.TestCase):
    def test_prime_size_required(self):
        with self.assertRaises(ValueError):
            mod.build_table(BACKENDS, 100)
        self.assertTrue(mod.is_prime(101))
        self.assertFalse(mod.is_prime(1))

    def test_coverage_every_slot_filled(self):
        table = mod.build_table(BACKENDS, 101)
        self.assertEqual(len(table), 101)
        self.assertEqual(set(table), set(BACKENDS))

    def test_balance_variance_at_most_one(self):
        counts = mod.balance(mod.build_table(BACKENDS, 1009))
        self.assertLessEqual(max(counts.values()) - min(counts.values()), 1)

    def test_permutation_is_a_permutation(self):
        perm = mod.permutation("backend-0", 101)
        self.assertEqual(sorted(perm), list(range(101)))

    def test_deterministic(self):
        self.assertEqual(mod.build_table(BACKENDS, 101),
                         mod.build_table(BACKENDS, 101))

    def test_minimal_disruption_on_removal(self):
        old = mod.build_table(BACKENDS, 1009)
        new = mod.build_table(BACKENDS[:-1], 1009)
        ratio = mod.remap_ratio(old, new)
        # Only roughly the removed backend's 1/7 share should move;
        # a reshuffle-everything table would remap ~6/7.
        self.assertLess(ratio, 0.25)
        self.assertGreater(ratio, 0.05)

    def test_rejects_duplicates_and_empty(self):
        with self.assertRaises(ValueError):
            mod.build_table(["a", "a"], 101)
        with self.assertRaises(ValueError):
            mod.build_table([], 101)


if __name__ == "__main__":
    unittest.main()
