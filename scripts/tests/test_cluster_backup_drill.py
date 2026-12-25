import copy
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import cluster_backup_drill as m


class BackupDrillTest(unittest.TestCase):
    def record(self):
        return copy.deepcopy(m.demo_record())

    def test_demo_record_valid(self):
        self.assertEqual(m.validate_record(self.record()), [])

    def test_boot_order_respects_deps(self):
        order = m.boot_order(self.record()["boot_deps"])
        self.assertLess(order.index("storage"), order.index("postgres"))
        self.assertLess(order.index("postgres"), order.index("apps"))

    def test_boot_cycle_rejected(self):
        with self.assertRaises(ValueError):
            m.boot_order({"a": ["b"], "b": ["a"]})

    def test_unknown_dependency_rejected(self):
        with self.assertRaises(ValueError):
            m.boot_order({"a": ["ghost"]})

    def test_stale_drill(self):
        r = self.record()
        r["restore_drill"]["age_days"] = 90
        self.assertTrue(any("stale" in f for f in m.validate_record(r)))

    def test_unverified_restore(self):
        r = self.record()
        r["restore_drill"]["verified_rows"] = 0
        self.assertTrue(any("rows" in f for f in m.validate_record(r)))

    def test_snapshot_must_be_encrypted_offsite(self):
        r = self.record()
        r["snapshot"] = {"encrypted": False, "offsite": False}
        findings = m.validate_record(r)
        self.assertTrue(any("encrypted" in f for f in findings))
        self.assertTrue(any("offsite" in f for f in findings))


if __name__ == "__main__":
    unittest.main()
