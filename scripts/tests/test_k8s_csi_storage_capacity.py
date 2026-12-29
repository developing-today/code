"""CSIStorageCapacity scheduler-fallback tests (#27142)."""

import importlib.util
import sys
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "k8s_csi_storage_capacity.py"
spec = importlib.util.spec_from_file_location("k8s_csi_storage_capacity", SCRIPT)
mod = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = mod
spec.loader.exec_module(mod)

C = mod.CapacityObject


class CsiCapacityTest(unittest.TestCase):
    def test_within_both_bounds_schedulable(self):
        obj = C(capacity_bytes=100, maximum_volume_bytes=40)
        self.assertEqual(mod.schedule(40, True, obj), "schedulable")

    def test_maximum_volume_size_is_distinct_bound(self):
        # Aggregate room (100) does not rescue a 41-byte volume.
        obj = C(capacity_bytes=100, maximum_volume_bytes=40)
        self.assertEqual(mod.schedule(41, True, obj), "unschedulable")

    def test_aggregate_bound(self):
        obj = C(capacity_bytes=100)
        self.assertEqual(mod.schedule(101, True, obj), "unschedulable")
        self.assertEqual(mod.schedule(100, True, obj), "schedulable")

    def test_missing_unset_zero_uniformly_unschedulable(self):
        for obj in (
            None,
            C(),
            C(capacity_bytes=0),
            C(capacity_bytes=None, maximum_volume_bytes=40),
        ):
            self.assertEqual(mod.schedule(1, True, obj), "unschedulable")

    def test_disabled_tracking_falls_back(self):
        self.assertEqual(mod.schedule(10**9, False, None), "fallback")
        self.assertEqual(mod.schedule(10**9, False, C(capacity_bytes=0)), "fallback")

    def test_modelling_errors_flagged(self):
        self.assertTrue(mod.check_object(C(capacity_bytes=-1)))
        self.assertTrue(mod.check_object(C(capacity_bytes=10, maximum_volume_bytes=20)))
        self.assertEqual(
            mod.check_object(C(capacity_bytes=100, maximum_volume_bytes=40)), []
        )


if __name__ == "__main__":
    unittest.main()
