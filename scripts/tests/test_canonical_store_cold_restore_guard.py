import copy
import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from canonical_store_cold_restore_guard import check  # noqa: E402

OK = {
    "stores": {
        "kaneo": {
            "backup_destinations": ["local", "r2", "drive"],
            "daily_retention_days": 30,
            "monthly_retention_months": 12,
            "cold_restore_hours": 2.5,
            "laptop_off_drill": True,
            "restore_counts_verified": True,
        },
        "grist": {
            "backup_destinations": ["local", "r2", "drive"],
            "daily_retention_days": 30,
            "monthly_retention_months": 12,
            "cold_restore_hours": 2.5,
            "laptop_off_drill": True,
            "restore_counts_verified": True,
        },
        "pad": {
            "backup_destinations": ["local", "r2", "drive"],
            "daily_retention_days": 30,
            "monthly_retention_months": 12,
            "cold_restore_hours": 2.5,
            "laptop_off_drill": True,
            "restore_counts_verified": True,
        },
    }
}


class TestGuard(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(check(copy.deepcopy(OK)), [])

    def test_missing_store(self):
        r = copy.deepcopy(OK)
        del r["stores"]["pad"]
        self.assertTrue(any("missing" in f for f in check(r)))

    def test_laptop_only_unnamed(self):
        r = copy.deepcopy(OK)
        r["stores"]["grist"]["laptop_only"] = True
        self.assertTrue(any("laptop-only" in f for f in check(r)))

    def test_missing_destination(self):
        r = copy.deepcopy(OK)
        r["stores"]["kaneo"]["backup_destinations"].remove("drive")
        self.assertTrue(any("drive backup" in f for f in check(r)))

    def test_retention_short(self):
        r = copy.deepcopy(OK)
        r["stores"]["kaneo"]["daily_retention_days"] = 7
        r["stores"]["kaneo"]["monthly_retention_months"] = 3
        self.assertEqual(len(check(r)), 2)

    def test_restore_untested(self):
        r = copy.deepcopy(OK)
        r["stores"]["pad"]["cold_restore_hours"] = None
        self.assertTrue(any("never tested" in f for f in check(r)))

    def test_restore_too_slow(self):
        r = copy.deepcopy(OK)
        r["stores"]["pad"]["cold_restore_hours"] = 9
        self.assertTrue(any("exceeds 4h" in f for f in check(r)))

    def test_no_drill_or_counts(self):
        r = copy.deepcopy(OK)
        r["stores"]["grist"]["laptop_off_drill"] = False
        r["stores"]["grist"]["restore_counts_verified"] = False
        self.assertEqual(len(check(r)), 2)

    def test_warm_standby_claimed(self):
        r = copy.deepcopy(OK)
        r["warm_standby_claimed"] = True
        self.assertTrue(any("warm standby" in f for f in check(r)))


if __name__ == "__main__":
    unittest.main()
