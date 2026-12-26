import sys, unittest

sys.path.insert(0, "scripts")
from world_retention_compaction_guard import Policy, validate


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(validate([Policy("x")]), [])

    def test_bad_0_unified_policy(self):
        self.assertTrue(validate([Policy("x", unified_policy=False)]))

    def test_bad_1_lens_depth_bounded(self):
        self.assertTrue(validate([Policy("x", lens_depth_bounded=False)]))

    def test_bad_2_causal_frontier_kept(self):
        self.assertTrue(validate([Policy("x", causal_frontier_kept=False)]))

    def test_bad_3_cdc_chunking(self):
        self.assertTrue(validate([Policy("x", cdc_chunking=False)]))

    def test_bad_4_packfile_dedup(self):
        self.assertTrue(validate([Policy("x", packfile_dedup=False)]))

    def test_bad_5_exports(self):
        self.assertTrue(validate([Policy("x", exports=("BagIt",))]))

    def test_bad_6_drops_frontier(self):
        self.assertTrue(validate([Policy("x", drops_frontier=True)]))


if __name__ == "__main__":
    unittest.main()
