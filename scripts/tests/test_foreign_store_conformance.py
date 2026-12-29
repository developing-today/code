import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from foreign_store_conformance import MemoryStore, run_conformance


class BrokenStore(MemoryStore):
    def get(self, key):
        value = super().get(key)
        if value is None:
            raise KeyError(key)
        return value


class StaleListingStore(MemoryStore):
    def __init__(self):
        super().__init__()
        self.deleted = set()

    def delete(self, key):
        if super().get(key) is not None:
            self.deleted.add(key)
        super().delete(key)

    def list(self, prefix):
        return sorted(
            set(super().list(prefix))
            | {key for key in self.deleted if key.startswith(prefix)}
        )


class RepeatDeleteDamagesNeighborStore(MemoryStore):
    def delete(self, key):
        if super().get(key) is None and key == "app/deleted":
            super().put("app/retained", b"damaged")
        super().delete(key)


class LeafAliasingStore(MemoryStore):
    """Listings keep full keys, but value storage drops the prefix."""

    def __init__(self):
        super().__init__()
        self.values = {}

    def put(self, key, value):
        super().put(key, value)
        self.values[key.rsplit("/", 1)[-1]] = value

    def get(self, key):
        if super().get(key) is None:
            return None
        return self.values[key.rsplit("/", 1)[-1]]


class TestConformance(unittest.TestCase):
    def test_reference_adapter_admitted(self):
        row = run_conformance(MemoryStore)
        self.assertTrue(row["admitted"], row)

    def test_all_checks_present(self):
        row = run_conformance(MemoryStore)
        self.assertEqual(len(row["checks"]), 9)

    def test_broken_adapter_not_admitted(self):
        row = run_conformance(BrokenStore)
        self.assertFalse(row["admitted"])
        self.assertTrue(row["checks"]["missing_none"].startswith("fail"))

    def test_deleted_key_must_disappear_from_prefix_listing(self):
        row = run_conformance(StaleListingStore)
        self.assertFalse(row["admitted"])
        self.assertEqual(
            row["checks"]["delete_absent"], "fail: delete updates prefix listing"
        )
        self.assertEqual(row["checks"]["prefix_list_sorted"], "pass")

    def test_repeat_delete_must_preserve_neighboring_value(self):
        row = run_conformance(RepeatDeleteDamagesNeighborStore)
        self.assertFalse(row["admitted"])
        self.assertEqual(
            row["checks"]["delete_absent"], "fail: delete preserves neighboring value"
        )
        self.assertEqual(row["checks"]["overwrite"], "pass")

    def test_matching_leaf_keys_do_not_alias_values(self):
        row = run_conformance(LeafAliasingStore)
        self.assertFalse(row["admitted"])
        self.assertEqual(
            row["checks"]["prefix_isolation"],
            "fail: prefix neighbors retain distinct values",
        )
        self.assertEqual(row["checks"]["prefix_list_sorted"], "pass")

    def test_partial_pass_recorded(self):
        row = run_conformance(BrokenStore)
        self.assertEqual(row["checks"]["round_trip"], "pass")

    def test_memory_round_trip_binary(self):
        store = MemoryStore()
        store.put("k", bytes(range(256)))
        self.assertEqual(store.get("k"), bytes(range(256)))

    def test_memory_prefix_isolation(self):
        store = MemoryStore()
        store.put("app/x", b"1")
        store.put("apple/x", b"2")
        self.assertEqual(store.list("app/"), ["app/x"])

    def test_memory_bad_key_refused(self):
        store = MemoryStore()
        for bad in ("", None, 42):
            with self.assertRaises(ValueError):
                store.put(bad, b"v")

    def test_memory_delete_idempotent(self):
        store = MemoryStore()
        store.delete("nope")
        store.put("k", b"v")
        store.delete("k")
        self.assertIsNone(store.get("k"))


if __name__ == "__main__":
    unittest.main()
