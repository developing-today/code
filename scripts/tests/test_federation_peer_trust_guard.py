import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from federation_peer_trust_guard import Record, validate


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(validate([Record("a")]), [])

    def test_0_trust_class_declared(self):
        self.assertTrue(validate([Record("a", trust_class_declared=False)]))

    def test_1_entitlement_checked(self):
        self.assertTrue(validate([Record("a", entitlement_checked=False)]))

    def test_2_inventory_bounded(self):
        self.assertTrue(validate([Record("a", inventory_bounded=False)]))

    def test_3_operator_cli(self):
        self.assertTrue(validate([Record("a", operator_cli=False)]))

    def test_4_untrusted_peer_refused(self):
        self.assertTrue(validate([Record("a", untrusted_peer_refused=False)]))

    def test_5_trust_downgrade_named(self):
        self.assertTrue(validate([Record("a", trust_downgrade_named=False)]))

    def test_6_replica_phase_gated(self):
        self.assertTrue(validate([Record("a", replica_phase_gated=False)]))


if __name__ == "__main__":
    unittest.main()
