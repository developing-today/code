import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from blinded_key_namespace_guard import Record, validate


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(validate([Record("a")]), [])

    def test_0_blinded_key_lookup(self):
        self.assertTrue(validate([Record("a", blinded_key_lookup=False)]))

    def test_1_query_privacy(self):
        self.assertTrue(validate([Record("a", query_privacy=False)]))

    def test_2_dual_signed_overlap(self):
        self.assertTrue(validate([Record("a", dual_signed_overlap=False)]))

    def test_3_skeleton_check_register(self):
        self.assertTrue(validate([Record("a", skeleton_check_register=False)]))

    def test_4_skeleton_check_display(self):
        self.assertTrue(validate([Record("a", skeleton_check_display=False)]))

    def test_5_confusable_rejected(self):
        self.assertTrue(validate([Record("a", confusable_rejected=False)]))

    def test_6_dnssec_validated(self):
        self.assertTrue(validate([Record("a", dnssec_validated=False)]))


if __name__ == "__main__":
    unittest.main()
