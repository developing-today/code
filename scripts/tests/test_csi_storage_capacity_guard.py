import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from csi_storage_capacity_guard import (
    audit_objects,
    effective_capacity,
    fits,
    topology_applies,
)


class T(unittest.TestCase):
    def test_capacity_fallback(self):
        self.assertEqual(effective_capacity({"capacity": 10}), 10)

    def test_maximum_wins(self):
        self.assertEqual(
            effective_capacity({"capacity": 10, "maximumVolumeSize": 4}), 4
        )

    def test_unset_both_insufficient(self):
        self.assertIsNone(effective_capacity({}))
        self.assertFalse(fits({}, 1))

    def test_fits_boundary(self):
        self.assertTrue(fits({"capacity": 10}, 10))
        self.assertFalse(fits({"capacity": 10}, 11))

    def test_absent_topology_applies_everywhere(self):
        self.assertTrue(topology_applies({}, {"zone": "a"}))

    def test_empty_topology_matches_nothing(self):
        self.assertFalse(topology_applies({"nodeTopology": {}}, {"zone": "a"}))

    def test_selector_matching(self):
        obj = {"capacity": 10, "nodeTopology": {"matchLabels": {"zone": "a"}}}
        self.assertTrue(fits(obj, 5, {"zone": "a"}))
        self.assertFalse(fits(obj, 5, {"zone": "b"}))

    def test_audit_findings(self):
        f = audit_objects(
            [
                {"name": "x"},
                {"name": "y", "capacity": 1, "nodeTopology": {}},
                {"name": "z", "capacity": 1, "maximumVolumeSize": 2},
            ]
        )
        self.assertEqual(len(f), 3)


if __name__ == "__main__":
    unittest.main()
