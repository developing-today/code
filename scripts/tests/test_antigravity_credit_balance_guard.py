import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from antigravity_credit_balance_guard import CreditBalance, validate


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([CreditBalance("agy")]), [])

    def test_no_account(self):
        self.assertTrue(validate([CreditBalance("")]))

    def test_bad_floor(self):
        self.assertTrue(validate([CreditBalance("agy", floor=0)]))

    def test_negative_balance(self):
        self.assertTrue(
            validate(
                [CreditBalance("agy", balance=-1, warned=True, reported_healthy=False)]
            )
        )

    def test_stale_reading(self):
        self.assertTrue(validate([CreditBalance("agy", reading_age_hours=72)]))

    def test_low_no_warning(self):
        self.assertTrue(validate([CreditBalance("agy", balance=15)]))

    def test_below_floor_attempt(self):
        self.assertTrue(
            validate(
                [
                    CreditBalance(
                        "agy",
                        balance=5,
                        warned=True,
                        generation_attempted=True,
                        reported_healthy=False,
                    )
                ]
            )
        )

    def test_below_floor_no_owner_false_healthy_duplicate(self):
        self.assertTrue(
            validate(
                [
                    CreditBalance(
                        "agy",
                        balance=5,
                        warned=True,
                        topup_owner="",
                        reported_healthy=False,
                    )
                ]
            )
        )
        self.assertTrue(validate([CreditBalance("agy", balance=5, warned=True)]))
        self.assertTrue(validate([CreditBalance("agy"), CreditBalance("agy")]))


if __name__ == "__main__":
    unittest.main()
