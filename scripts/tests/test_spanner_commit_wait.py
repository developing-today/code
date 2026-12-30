import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from spanner_commit_wait import (
    bounded_staleness_timestamp,
    can_serve_read,
    commit_timestamp,
    commit_wait_seconds,
    externally_consistent,
    group_t_safe,
    tt_now,
)


class T(unittest.TestCase):
    def test_interval_width_is_two_epsilon(self):
        interval = tt_now(100.0, 0.007)
        self.assertAlmostEqual(interval.earliest, 99.993)
        self.assertAlmostEqual(interval.latest, 100.007)
        self.assertAlmostEqual(interval.width, 0.014)

    def test_commit_timestamp_is_latest(self):
        self.assertAlmostEqual(commit_timestamp(100.0, 0.007), 100.007)

    def test_commit_wait_overlaps_replication(self):
        self.assertAlmostEqual(commit_wait_seconds(0.007), 0.014)
        self.assertAlmostEqual(commit_wait_seconds(0.007, 0.010), 0.004)
        self.assertEqual(commit_wait_seconds(0.007, 0.020), 0.0)

    def test_external_consistency(self):
        # T2 starts after T1 acked: s2 must exceed s1.
        self.assertTrue(externally_consistent(10.0, 10.01, 10.02, 10.03))
        self.assertFalse(externally_consistent(10.0, 10.01, 10.02, 10.0))
        # Overlapping transactions carry no ordering obligation.
        self.assertTrue(externally_consistent(10.0, 10.01, 10.005, 9.99))

    def test_t_safe_bounds_reads(self):
        safe = group_t_safe([50.0, 48.5, 49.0])
        self.assertEqual(safe, 48.5)
        self.assertTrue(can_serve_read(48.5, safe))
        self.assertFalse(can_serve_read(48.6, safe))

    def test_bounded_staleness_never_from_future(self):
        ts = bounded_staleness_timestamp(100.0, 0.007, 5.0)
        self.assertAlmostEqual(ts, 94.993)
        self.assertLessEqual(ts, tt_now(100.0, 0.007).earliest)

    def test_invalid_parameters_rejected(self):
        with self.assertRaises(ValueError):
            tt_now(100.0, -0.001)
        with self.assertRaises(ValueError):
            group_t_safe([])
        with self.assertRaises(ValueError):
            bounded_staleness_timestamp(100.0, 0.007, -1.0)


if __name__ == "__main__":
    unittest.main()
