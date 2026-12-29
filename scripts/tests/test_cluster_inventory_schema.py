import copy, os, sys, unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from cluster_inventory_schema import example_records, shortlist, validate_record


class T(unittest.TestCase):
    def setUp(self):
        self.r = example_records()

    def test_complete_records_shortlist_three(self):
        ok, f, ranked = shortlist(self.r)
        self.assertTrue(ok)
        self.assertEqual(len(ranked), 3)

    def test_missing_nic_spec_refuses_ranking(self):
        del self.r[0]["nics"]
        ok, f, ranked = shortlist(self.r)
        self.assertFalse(ok)
        self.assertEqual(ranked, [])

    def test_drive_missing_smart_flagged(self):
        del self.r[0]["drives"][0]["smart_health"]
        self.assertTrue(validate_record(self.r[0]))

    def test_unhealthy_hdds_cannot_carry_tier(self):
        for rec in self.r[:3]:
            for d in rec["drives"]:
                if d["kind"] == "hdd":
                    d["smart_health"] = "failing"
        ok, f, ranked = shortlist(self.r)
        self.assertFalse(ok)

    def test_count_out_of_range_refused(self):
        ok, f, ranked = shortlist(self.r, count=6)
        self.assertFalse(ok)

    def test_missing_bmc_ip_flagged(self):
        self.r[0]["bmc_kvm_ip"] = "unknown"
        self.assertTrue(any("bmc_kvm_ip" in x for x in validate_record(self.r[0])))

    def test_gpu_recorded_not_required_to_plan(self):
        self.r[0]["gpu"] = "none"
        self.assertEqual(validate_record(self.r[0]), [])


if __name__ == "__main__":
    unittest.main()
