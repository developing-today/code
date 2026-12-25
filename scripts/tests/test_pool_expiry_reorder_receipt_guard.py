import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from pool_expiry_reorder_receipt_guard import ReorderReceipt, validate


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([ReorderReceipt("alt")]), [])

    def test_stale_measurement(self):
        self.assertTrue(validate([ReorderReceipt("alt", measurement_age_hours=72)]))

    def test_reserve_not_last(self):
        self.assertTrue(
            validate([ReorderReceipt("alt", after_order=("reserve", "a", "b"))])
        )

    def test_pool_set_changed(self):
        self.assertTrue(
            validate([ReorderReceipt("alt", after_order=("b", "c", "reserve"))])
        )

    def test_duplicate_pool(self):
        self.assertTrue(
            validate(
                [
                    ReorderReceipt(
                        "alt",
                        before_order=("a", "a", "reserve"),
                        after_order=("a", "a", "reserve"),
                    )
                ]
            )
        )

    def test_unchanged_claimed_applied(self):
        self.assertTrue(
            validate([ReorderReceipt("alt", after_order=("a", "b", "reserve"))])
        )

    def test_no_rollback(self):
        self.assertTrue(validate([ReorderReceipt("alt", rollback_named=False)]))

    def test_unapplied_stale_ok(self):
        self.assertEqual(
            validate(
                [
                    ReorderReceipt(
                        "alt",
                        measurement_age_hours=72,
                        applied=False,
                        rollback_named=False,
                    )
                ]
            ),
            [],
        )


if __name__ == "__main__":
    unittest.main()
