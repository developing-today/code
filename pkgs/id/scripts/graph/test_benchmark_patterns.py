"""Boundary tests for benchmark_patterns.measure (#23470)."""
import sqlite3
import unittest
from unittest.mock import Mock

from benchmark_patterns import MAX_COUNT, benchmark, measure


class MeasureBoundaryTest(unittest.TestCase):
    def test_malformed_inputs_raise_without_calling_fn(self):
        calls = []
        def fn():
            calls.append(1)
            return "ok"
        for bad_fn, count in (
            (None, 3), ("fn", 3), (fn, 0), (fn, -1), (fn, True),
            (fn, 2.5), (fn, "3"), (fn, None),
        ):
            with self.subTest(fn=bad_fn, count=count):
                with self.assertRaises(ValueError):
                    measure(bad_fn, count)
        self.assertEqual(calls, [])

    def test_oversized_count_raises_without_calling_fn(self):
        # Oracle (#23539): count above the cap is refused up front.
        calls = []
        with self.assertRaises(ValueError):
            measure(lambda: calls.append(1), MAX_COUNT + 1)
        self.assertEqual(calls, [])

    def test_malformed_collection_fails_closed(self):
        # Oracle (#23539): benchmark() raises ValueError, never
        # AttributeError, on a malformed collection.
        for bad in (None, object(), "x", 42):
            with self.subTest(collection=bad):
                with self.assertRaises(ValueError):
                    benchmark(bad)

    def test_malformed_db_fails_closed_before_insert(self):
        # Oracle (#23652): a non-connection, closed or schema-less db
        # raises ValueError, never AttributeError/sqlite3 errors, and
        # insert is never called (no partial benchmark work).
        closed = sqlite3.connect(":memory:")
        closed.close()
        for bad_db in (object(), "x", 42, None, closed,
                       sqlite3.connect(":memory:")):
            collection = Mock(spec=["insert", "db"])
            collection.db = bad_db
            with self.subTest(db=bad_db), self.assertRaisesRegex(
                    ValueError, "expected a collection with insert and db"):
                benchmark(collection)
            collection.insert.assert_not_called()

    def test_valid_measurement(self):
        result, elapsed = measure(lambda: 42, 3)
        self.assertEqual(result, 42)
        self.assertGreaterEqual(elapsed, 0)


if __name__ == "__main__":
    unittest.main()
