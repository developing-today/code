import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from bedside_decision_inventory_guard import (
    Allocation,
    Quantity,
    Rating,
    ReceiptMatch,
    add_quantities,
    compare_ratings,
    reconcile_allocations,
    stock_update,
    validate_receipts,
)


class T(unittest.TestCase):
    def test_sound_ratings(self):
        self.assertEqual(compare_ratings([Rating("a", 4), Rating("b", 2)]), [])

    def test_unknown_never_zero(self):
        self.assertTrue(compare_ratings([Rating("a", None)]))

    def test_weight_explicit(self):
        self.assertTrue(compare_ratings([Rating("a", 4, 0)]))

    def test_bits_bytes_not_conflated(self):
        total, f = add_quantities(Quantity(1, "byte"), Quantity(8, "bit"))
        self.assertIsNone(total)
        self.assertTrue(f)

    def test_currency_not_conflated_same_unit_adds(self):
        self.assertIsNone(add_quantities(Quantity(1, "USD"), Quantity(1, "EUR"))[0])
        total, f = add_quantities(Quantity(1.5, "USD"), Quantity(2.5, "USD"))
        self.assertEqual((total.amount, f), (4.0, []))

    def test_ambiguous_receipt_needs_review(self):
        self.assertTrue(validate_receipts([ReceiptMatch("m", True, False, True)]))
        self.assertEqual(validate_receipts([ReceiptMatch("m", True, True, True)]), [])

    def test_allocations_reconcile_no_double_tag(self):
        self.assertEqual(
            reconcile_allocations(10.0, [Allocation("a", 6), Allocation("b", 4)]), []
        )
        self.assertTrue(reconcile_allocations(10.0, [Allocation("a", 6)]))
        self.assertTrue(
            reconcile_allocations(10.0, [Allocation("a", 6), Allocation("a", 4)])
        )

    def test_concurrent_stock_conflicts(self):
        self.assertTrue(stock_update(3, 3)[0])
        self.assertFalse(stock_update(3, 2)[0])


if __name__ == "__main__":
    unittest.main()
