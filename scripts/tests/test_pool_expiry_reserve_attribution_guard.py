import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from pool_expiry_reserve_attribution_guard import validate


class T(unittest.TestCase):
    def test_0_ok(self):
        got = validate(
            {
                "burn_pp": 2,
                "attributed_pp": 2,
                "consumer_named": True,
                "reserve_expiry": "2026-12-28",
                "reserve_touched": True,
                "expiry_order_checked": True,
                "alert_raised": True,
            }
        )
        exp = []
        self.assertEqual(bool(got), bool(exp), got)
        for e in exp:
            self.assertTrue(any(e in g for g in got), got)

    def test_1_burn(self):
        got = validate({"reserve_expiry": "x"})
        exp = ["burn unknown"]
        self.assertEqual(bool(got), bool(exp), got)
        for e in exp:
            self.assertTrue(any(e in g for g in got), got)

    def test_2_consumer(self):
        got = validate({"burn_pp": 3, "attributed_pp": 3, "reserve_expiry": "x"})
        exp = ["named consumer"]
        self.assertEqual(bool(got), bool(exp), got)
        for e in exp:
            self.assertTrue(any(e in g for g in got), got)

    def test_3_unattr(self):
        got = validate(
            {
                "burn_pp": 16,
                "attributed_pp": 2,
                "consumer_named": True,
                "reserve_expiry": "x",
            }
        )
        exp = ["unattributed"]
        self.assertEqual(bool(got), bool(exp), got)
        for e in exp:
            self.assertTrue(any(e in g for g in got), got)

    def test_4_order(self):
        got = validate(
            {
                "burn_pp": 1,
                "attributed_pp": 1,
                "consumer_named": True,
                "reserve_expiry": "x",
                "reserve_touched": True,
                "alert_raised": True,
            }
        )
        exp = ["expiry-order"]
        self.assertEqual(bool(got), bool(exp), got)
        for e in exp:
            self.assertTrue(any(e in g for g in got), got)

    def test_5_alert(self):
        got = validate(
            {
                "burn_pp": 1,
                "attributed_pp": 1,
                "consumer_named": True,
                "reserve_expiry": "x",
                "reserve_touched": True,
                "expiry_order_checked": True,
            }
        )
        exp = ["without alert"]
        self.assertEqual(bool(got), bool(exp), got)
        for e in exp:
            self.assertTrue(any(e in g for g in got), got)

    def test_6_expiry(self):
        got = validate({"burn_pp": 0, "attributed_pp": 0})
        exp = ["expiry unknown"]
        self.assertEqual(bool(got), bool(exp), got)
        for e in exp:
            self.assertTrue(any(e in g for g in got), got)

    def test_7_earlier(self):
        got = validate(
            {
                "burn_pp": 1,
                "attributed_pp": 1,
                "consumer_named": True,
                "reserve_expiry": "x",
                "reserve_touched": True,
                "expiry_order_checked": True,
                "alert_raised": True,
                "earlier_expiring_available": True,
            }
        )
        exp = ["earlier-expiring"]
        self.assertEqual(bool(got), bool(exp), got)
        for e in exp:
            self.assertTrue(any(e in g for g in got), got)


if __name__ == "__main__":
    unittest.main()
