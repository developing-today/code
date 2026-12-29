import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import rng_migration_order_guard as g


def app(name, hits, **kw):
    base = {"name": name, "hits": hits, "golden_vectors": True, "seed_compatible": True}
    base.update(kw)
    return base


class T(unittest.TestCase):
    def test_order_by_hits_then_name(self):
        r = g.evaluate([app("b", 2), app("a", 5), app("c", 5)])
        self.assertEqual(r["order"], ["a", "c", "b"])
        self.assertEqual(r["findings"], [])

    def test_blocked_no_golden(self):
        r = g.evaluate([app("a", 3, golden_vectors=False)])
        self.assertEqual(r["blocked"], {"a": ["no golden vectors"]})
        self.assertEqual(r["order"], [])

    def test_blocked_seed(self):
        r = g.evaluate([app("a", 3, seed_compatible=False)])
        self.assertIn("seed compatibility undeclared", r["blocked"]["a"])

    def test_blocked_both_reasons(self):
        r = g.evaluate([app("a", 3, golden_vectors=False, seed_compatible=False)])
        self.assertEqual(len(r["blocked"]["a"]), 2)

    def test_migrated_with_hits(self):
        r = g.evaluate([app("a", 1, migrated=True)])
        self.assertTrue(any("hits remain" in f for f in r["findings"]))

    def test_migrated_clean(self):
        r = g.evaluate([app("a", 0, migrated=True)])
        self.assertEqual(r["findings"], [])

    def test_zero_hits_unmarked(self):
        r = g.evaluate([app("a", 0)])
        self.assertTrue(any("not marked migrated" in f for f in r["findings"]))

    def test_duplicate_and_bad_hits(self):
        r = g.evaluate([app("a", 1), app("a", 1), app("b", -1), {}])
        self.assertTrue(any("duplicate" in f for f in r["findings"]))
        self.assertTrue(any("negative" in f for f in r["findings"]))
        self.assertTrue(any("unnamed" in f for f in r["findings"]))


if __name__ == "__main__":
    unittest.main()
