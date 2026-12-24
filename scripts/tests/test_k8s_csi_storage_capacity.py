import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from k8s_csi_storage_capacity import (
    parse_quantity, schedulable, topology_matches, validate_capacity_object,
)

DRIVER_ON = {"spec": {"storageCapacity": True}}
DRIVER_OFF = {"spec": {"storageCapacity": False}}


def capacity_obj(capacity="100Gi", maximum="10Gi"):
    spec = {
        "storageClassName": "fast",
        "nodeTopology": {"matchLabels": {"zone": "a"}},
    }
    if capacity is not None:
        spec["capacity"] = capacity
    if maximum is not None:
        spec["maximumVolumeSize"] = maximum
    return {"spec": spec}


class CsiStorageCapacityTest(unittest.TestCase):
    def test_parse_quantity(self):
        self.assertEqual(1024, parse_quantity("1Ki"))
        self.assertEqual(10 * 1024**3, parse_quantity("10Gi"))
        self.assertEqual(5_000_000, parse_quantity("5M"))
        self.assertIsNone(parse_quantity(None))
        with self.assertRaises(ValueError):
            parse_quantity("lots")

    def test_request_over_max_but_under_aggregate_rejected(self):
        ok, reason = schedulable(DRIVER_ON, capacity_obj(), "20Gi")
        self.assertFalse(ok)
        self.assertIn("maximumVolumeSize", reason)

    def test_request_within_both_fits(self):
        ok, _ = schedulable(DRIVER_ON, capacity_obj(), "10Gi")
        self.assertTrue(ok)

    def test_missing_unset_zero_capacity_uniformly_unschedulable(self):
        for obj in (None, capacity_obj(capacity=None),
                    capacity_obj(capacity=0), capacity_obj(capacity="0")):
            ok, _ = schedulable(DRIVER_ON, obj, "1Gi")
            self.assertFalse(ok, obj)

    def test_disabled_driver_falls_back(self):
        ok, reason = schedulable(DRIVER_OFF, None, "1Gi")
        self.assertTrue(ok)
        self.assertIn("disabled", reason)

    def test_unset_maximum_defaults_to_aggregate(self):
        obj = capacity_obj(capacity="10Gi", maximum=None)
        self.assertTrue(schedulable(DRIVER_ON, obj, "10Gi")[0])
        self.assertFalse(schedulable(DRIVER_ON, obj, "11Gi")[0])

    def test_zero_maximum_and_bad_request(self):
        obj = capacity_obj(maximum=0)
        self.assertFalse(schedulable(DRIVER_ON, obj, "1Gi")[0])
        self.assertFalse(schedulable(DRIVER_ON, capacity_obj(), 0)[0])

    def test_validate_and_topology(self):
        errors, _ = validate_capacity_object(
            capacity_obj(capacity="10Gi", maximum="20Gi"), DRIVER_ON)
        self.assertTrue(any("exceeds" in e for e in errors))
        errors, warnings = validate_capacity_object(capacity_obj(), DRIVER_OFF)
        self.assertEqual([], errors)
        self.assertTrue(warnings)
        self.assertTrue(topology_matches(capacity_obj(), {"zone": "a", "x": "y"}))
        self.assertFalse(topology_matches(capacity_obj(), {"zone": "b"}))


if __name__ == "__main__":
    unittest.main()
