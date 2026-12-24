import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from reporting_architecture_guard import check_plan, drain_due, CATEGORIES

GOOD = {"category_chats": list(CATEGORIES)}


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(check_plan(GOOD), [])

    def test_drain_thresholds(self):
        self.assertTrue(drain_due(10, 0))
        self.assertTrue(drain_due(1, 15))
        self.assertFalse(drain_due(9, 14.9))

    def test_missing_category(self):
        self.assertTrue(
            any(
                "category map" in f for f in check_plan({"category_chats": ["reports"]})
            )
        )

    def test_insert_only(self):
        self.assertTrue(
            any(
                "insert-only" in f
                for f in check_plan({**GOOD, "jobs_read_category_chat": True})
            )
        )

    def test_reroute_unapproved(self):
        self.assertTrue(
            any(
                "approves" in f for f in check_plan({**GOOD, "rerouting_shipped": True})
            )
        )

    def test_forecast_basis_range_scored(self):
        f = check_plan({**GOOD, "quota_forecast": {"basis": "vibes"}})
        self.assertEqual(len(f), 3)

    def test_page_owner_stale_mobile(self):
        f = check_plan({**GOOD, "report_pages": [{"name": "x", "stale": True}]})
        self.assertEqual(len(f), 3)

    def test_cron_reason(self):
        self.assertTrue(
            any(
                "named reason" in f
                for f in check_plan({**GOOD, "surviving_crons": [{"name": "c"}]})
            )
        )


if __name__ == "__main__":
    unittest.main()
