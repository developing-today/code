"""Boundary tests for benchmark_patterns.measure (#23470)."""
import unittest

from benchmark_patterns import measure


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

    def test_valid_measurement(self):
        result, elapsed = measure(lambda: 42, 3)
        self.assertEqual(result, 42)
        self.assertGreaterEqual(elapsed, 0)


if __name__ == "__main__":
    unittest.main()
