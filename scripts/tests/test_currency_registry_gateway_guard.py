import sys, unittest

sys.path.insert(0, "scripts")
from currency_registry_gateway_guard import CurrencyGateway, validate


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(validate([CurrencyGateway("x")]), [])

    def test_bad_0_registry_anchored(self):
        self.assertTrue(validate([CurrencyGateway("x", registry_anchored=False)]))

    def test_bad_1_account_factory(self):
        self.assertTrue(validate([CurrencyGateway("x", account_factory=False)]))

    def test_bad_2_single_writer(self):
        self.assertTrue(validate([CurrencyGateway("x", single_writer=False)]))

    def test_bad_3_idempotent_intents(self):
        self.assertTrue(validate([CurrencyGateway("x", idempotent_intents=False)]))

    def test_bad_4_two_way_reconciliation(self):
        self.assertTrue(validate([CurrencyGateway("x", two_way_reconciliation=False)]))

    def test_bad_5_snapshot_signed(self):
        self.assertTrue(validate([CurrencyGateway("x", snapshot_signed=False)]))

    def test_bad_6_supply_audit(self):
        self.assertTrue(validate([CurrencyGateway("x", supply_audit=False)]))


if __name__ == "__main__":
    unittest.main()
