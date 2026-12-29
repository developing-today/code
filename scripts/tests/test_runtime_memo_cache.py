import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from runtime_memo_cache import RuntimeMemoCache, memo_key


class RuntimeMemoCacheTests(unittest.TestCase):
    def test_key_domain_and_level_separation(self):
        self.assertNotEqual(memo_key("L1", "a", b"x"), memo_key("L1", "b", b"x"))
        self.assertNotEqual(memo_key("L1", "a", b"x"), memo_key("L2", "a", b"x"))
        self.assertEqual(memo_key("L1", "a", b"x"), memo_key("L1", "a", b"x"))

    def test_l4_requires_viewer_and_others_refuse_it(self):
        with self.assertRaises(ValueError):
            memo_key("L4", "cut", b"x")
        with self.assertRaises(ValueError):
            memo_key("L1", "pure", b"x", viewer="seat-1")
        self.assertNotEqual(
            memo_key("L4", "cut", b"x", viewer="seat-1"),
            memo_key("L4", "cut", b"x", viewer="seat-2"),
        )

    def test_singleflight_join_and_abort(self):
        cache = RuntimeMemoCache()
        key = memo_key("L1", "pure", b"x")
        self.assertEqual(cache.begin(key), "compute")
        self.assertEqual(cache.begin(key), "join")
        cache.abort(key)
        self.assertEqual(cache.begin(key), "compute")

    def test_fuel_bounded_sharing(self):
        cache = RuntimeMemoCache()
        key = memo_key("L3", "journal", b"x")
        cache.begin(key)
        self.assertTrue(cache.put(key, b"r", fuel_spent=50))
        self.assertEqual(cache.get(key, 50), b"r")
        self.assertIsNone(cache.get(key, 49))

    def test_zero_trust_digest_mismatch_evicts(self):
        cache = RuntimeMemoCache()
        key = memo_key("L1", "pure", b"x")
        cache.put(key, b"good", fuel_spent=1)
        cache._entries[key].result = b"tampered"
        self.assertIsNone(cache.get(key, 100))
        self.assertEqual(len(cache), 0)

    def test_oversized_result_refused_not_stored(self):
        cache = RuntimeMemoCache(max_bytes=4)
        key = memo_key("L1", "pure", b"x")
        self.assertFalse(cache.put(key, b"12345", fuel_spent=1))
        self.assertEqual(len(cache), 0)

    def test_lru_eviction_by_entries_and_bytes(self):
        cache = RuntimeMemoCache(max_entries=2, max_bytes=100)
        keys = [memo_key("L1", "pure", bytes([i])) for i in range(3)]
        for k in keys:
            cache.put(k, b"r", fuel_spent=1)
        self.assertEqual(len(cache), 2)
        self.assertIsNone(cache.get(keys[0], 10))
        self.assertEqual(cache.get(keys[2], 10), b"r")


if __name__ == "__main__":
    unittest.main()
