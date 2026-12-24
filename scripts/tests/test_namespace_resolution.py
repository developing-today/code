import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import namespace_resolution as ns  # noqa: E402


class NamespaceResolutionTest(unittest.TestCase):
    def test_jitter_bounds_and_determinism(self):
        for i in range(50):
            refresh = ns.jittered_refresh(100.0, f"hub-{i}")
            self.assertGreaterEqual(refresh, 64.0)
            self.assertLessEqual(refresh, 96.0)
        self.assertEqual(ns.jittered_refresh(100.0, "hub-a"),
                         ns.jittered_refresh(100.0, "hub-a"))
        self.assertNotEqual(ns.jittered_refresh(100.0, "hub-a"),
                            ns.jittered_refresh(100.0, "hub-b"))

    def test_jitter_rejects_bad_lease(self):
        with self.assertRaises(ValueError):
            ns.jittered_refresh(0, "hub-a")

    def test_negative_cache_ttl(self):
        cache = ns.NegativeCache(max_bytes=1024)
        self.assertTrue(cache.put("gone.example", now=0.0, ttl=60.0))
        self.assertTrue(cache.is_negative("gone.example", now=59.0))
        self.assertFalse(cache.is_negative("gone.example", now=60.0))
        self.assertEqual(len(cache), 0)

    def test_negative_cache_lru_eviction_and_ceiling(self):
        # entry size = len(name) + 32; "a"*32 -> 64 bytes each
        cache = ns.NegativeCache(max_bytes=128)
        cache.put("a" * 32, now=0.0, ttl=100.0)
        cache.put("b" * 32, now=0.0, ttl=100.0)
        self.assertTrue(cache.is_negative("a" * 32, now=1.0))  # touch a
        cache.put("c" * 32, now=2.0, ttl=100.0)  # evicts b (LRU)
        self.assertTrue(cache.is_negative("a" * 32, now=3.0))
        self.assertFalse(cache.is_negative("b" * 32, now=3.0))
        self.assertLessEqual(cache.bytes_used, 128)
        self.assertFalse(cache.put("x" * 500, now=0.0, ttl=10.0))

    def test_coalesce_singleflight(self):
        plan = ns.coalesce([("alice", "r1"), ("bob", "r2"),
                            ("alice", "r3"), ("alice", "r1")])
        self.assertEqual(plan, {"alice": ["r1", "r3"], "bob": ["r2"]})

    def test_snapshot_digest_verification(self):
        snap = {"alice": "id:1", "bob": "id:2"}
        digest = ns.snapshot_digest(snap)
        self.assertTrue(ns.verify_snapshot(
            {"bob": "id:2", "alice": "id:1"}, digest))
        self.assertFalse(ns.verify_snapshot(
            {"alice": "id:9", "bob": "id:2"}, digest))

    def test_offline_fallback_and_staleness(self):
        petnames = {"mom": "id:7"}
        snap = {"mom": "id:8", "alice": "id:1"}
        fresh = ns.resolve_offline("mom", petnames, snap,
                                   snapshot_age=10, max_stale=60)
        self.assertEqual(fresh["target"], "id:7")
        self.assertEqual(fresh["source"], "petname")
        self.assertFalse(fresh["stale"])
        stale = ns.resolve_offline("alice", petnames, snap,
                                   snapshot_age=3600, max_stale=60)
        self.assertEqual(stale["source"], "snapshot")
        self.assertTrue(stale["stale"])
        self.assertIsNone(ns.resolve_offline(
            "nobody", petnames, snap, snapshot_age=0, max_stale=60))


if __name__ == "__main__":
    unittest.main()
