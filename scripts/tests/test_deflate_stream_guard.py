import sys
import unittest
import zlib
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from deflate_stream_guard import (InflateCapExceeded, InflateGuard,
                                  decompress_capped, estimate_expansion)


def deflate(raw):
    comp = zlib.compressobj(wbits=-zlib.MAX_WBITS)
    return comp.compress(raw) + comp.flush()


class DeflateGuardTests(unittest.TestCase):
    def test_round_trip_under_caps(self):
        raw = b"abc123 " * 500
        self.assertEqual(decompress_capped(deflate(raw)), raw)

    def test_max_inflated_cap_aborts(self):
        blob = deflate(b"x" * 100000)
        with self.assertRaises(InflateCapExceeded) as ctx:
            decompress_capped(blob, max_inflated=1000)
        self.assertEqual(ctx.exception.kind, "max-inflated")

    def test_ratio_cap_aborts_zip_bomb(self):
        blob = deflate(b"\x00" * 2000000)
        with self.assertRaises(InflateCapExceeded) as ctx:
            decompress_capped(blob, max_inflated=10**9, max_ratio=10.0)
        self.assertEqual(ctx.exception.kind, "expansion-ratio")

    def test_guard_rejects_bad_config(self):
        with self.assertRaises(ValueError):
            InflateGuard(max_inflated=0)
        with self.assertRaises(ValueError):
            InflateGuard(max_ratio=1.0)

    def test_ratio_not_judged_on_tiny_input(self):
        guard = InflateGuard(max_inflated=10**6, max_ratio=2.0)
        guard.account(10, 500)  # below RATIO_MIN_INPUT: no ratio verdict
        self.assertEqual(guard.produced, 500)

    def test_account_rejects_negative(self):
        with self.assertRaises(ValueError):
            InflateGuard().account(-1, 0)

    def test_estimate_expansion_overlapping_match(self):
        tokens = [("literal", 1), ("match", 258, 1)]
        self.assertEqual(estimate_expansion(tokens), 259)

    def test_estimate_expansion_window_bound(self):
        with self.assertRaises(ValueError):
            estimate_expansion([("match", 10, 32769)])
        with self.assertRaises(ValueError):
            estimate_expansion([("bogus", 1)])


if __name__ == "__main__":
    unittest.main()
