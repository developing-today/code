import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from waiting_pool_cap import WaitingPool  # noqa: E402


class WaitingPoolCapTest(unittest.TestCase):
    def test_total_row_cap_bounds_sybil_flood(self):
        pool = WaitingPool(max_rows=5, max_bytes=10**6, per_sender=100)
        for i in range(50):
            pool.admit(f"sybil-{i}", 10, now=i)
        self.assertEqual(pool.stats()["rows"], 5)

    def test_total_byte_cap(self):
        pool = WaitingPool(max_rows=100, max_bytes=100, per_sender=100)
        for i in range(20):
            pool.admit(f"s{i}", 30, now=i)
        self.assertLessEqual(pool.stats()["bytes"], 100)

    def test_per_sender_cap(self):
        pool = WaitingPool(max_rows=100, max_bytes=10**6, per_sender=2)
        self.assertTrue(pool.admit("s", 1, now=0)[0])
        self.assertTrue(pool.admit("s", 1, now=1)[0])
        ok, why = pool.admit("s", 1, now=2)
        self.assertFalse(ok)
        self.assertIn("per-sender", why)

    def test_oldest_unauthenticated_evicted_first(self):
        pool = WaitingPool(max_rows=2, max_bytes=10**6, per_sender=10)
        pool.admit("old", 1, now=0)
        pool.admit("newer", 1, now=1)
        ok, evicted = pool.admit("third", 1, now=2)
        self.assertTrue(ok)
        self.assertEqual(evicted, 1)
        self.assertEqual([r["sender"] for r in pool.rows],
                         ["newer", "third"])

    def test_authenticated_never_evicted_for_unauthenticated(self):
        pool = WaitingPool(max_rows=1, max_bytes=10**6, per_sender=10)
        pool.admit("auth", 1, now=0, authenticated=True)
        ok, why = pool.admit("anon", 1, now=1)
        self.assertFalse(ok)
        self.assertIn("authenticated", why)
        self.assertEqual(pool.rows[0]["sender"], "auth")

    def test_oversize_row_refused(self):
        pool = WaitingPool(max_rows=10, max_bytes=100, per_sender=10)
        self.assertFalse(pool.admit("s", 101, now=0)[0])

    def test_prune_on_open_expires_then_caps(self):
        pool = WaitingPool(max_rows=2, max_bytes=10**6, per_sender=10,
                           ttl=60)
        pool.rows = [
            {"sender": "a", "size": 1, "at": 0, "authenticated": False},
            {"sender": "b", "size": 1, "at": 100, "authenticated": False},
            {"sender": "c", "size": 1, "at": 101, "authenticated": False},
            {"sender": "d", "size": 1, "at": 102, "authenticated": False},
        ]
        pool._bytes = 4
        pool._per_sender = {"a": 1, "b": 1, "c": 1, "d": 1}
        pruned = pool.prune_on_open(now=120)
        self.assertEqual(pruned, 2)  # a expired, b over cap
        self.assertEqual([r["sender"] for r in pool.rows], ["c", "d"])

    def test_invalid_rows_refused(self):
        pool = WaitingPool()
        self.assertFalse(pool.admit("", 1, now=0)[0])
        self.assertFalse(pool.admit("s", 0, now=0)[0])
        self.assertFalse(pool.admit("s", -1, now=0)[0])


if __name__ == "__main__":
    unittest.main()
