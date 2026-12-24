import copy
import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from cluster_storage_design import (  # noqa: E402
    example_design, validate_storage_design)


class ClusterStorageDesignTest(unittest.TestCase):
    def setUp(self):
        self.design = example_design()

    def test_complete_design_validates(self):
        self.assertEqual(validate_storage_design(self.design), (True, []))

    def test_missing_smart_baseline_refused(self):
        del self.design["drives"][0]["smart_baseline"]
        ok, findings = validate_storage_design(self.design)
        self.assertFalse(ok)
        self.assertTrue(any("SMART baseline" in f for f in findings))

    def test_duplicate_serial_refused(self):
        self.design["drives"][1]["serial"] = self.design["drives"][0]["serial"]
        ok, findings = validate_storage_design(self.design)
        self.assertFalse(ok)
        self.assertTrue(any("duplicate drive serial" in f for f in findings))

    def test_hdd_topology_must_be_three_by_four_raid10(self):
        self.design["tiers"]["hdd"]["drive_serials"].pop()
        ok, findings = validate_storage_design(self.design)
        self.assertFalse(ok)
        self.assertTrue(any("3 hosts x 4" in f for f in findings))

    def test_nvme_tier_must_be_samsung_990(self):
        drive = next(d for d in self.design["drives"]
                     if d["serial"] == "NVME-0")
        drive["model"] = "Other NVMe"
        ok, findings = validate_storage_design(self.design)
        self.assertFalse(ok)
        self.assertTrue(any("Samsung 990" in f for f in findings))

    def test_mid_tier_must_be_raid100_stripe3_mirror2(self):
        self.design["tiers"]["mid"]["stripe_width"] = 2
        ok, findings = validate_storage_design(self.design)
        self.assertFalse(ok)
        self.assertTrue(any("stripe x3" in f for f in findings))

    def test_uncommitted_layout_and_hashicorp_refused(self):
        self.design["config_committed"] = False
        self.design["rationale"] += " via HashiCorp Vault"
        ok, findings = validate_storage_design(self.design)
        self.assertFalse(ok)
        self.assertTrue(any("committed as config" in f for f in findings))
        self.assertTrue(any("HashiCorp" in f for f in findings))


if __name__ == "__main__":
    unittest.main()
