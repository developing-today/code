import sys, unittest
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from event_pipeline_drain_policy import (
    DrainError, classify_cron, cron_triage, dedupe_items,
    drain_decision, drain_plan, thresholds)

class T(unittest.TestCase):
    def test_defaults(self):
        t = thresholds("new-issue")
        self.assertEqual((t["count"], t["age_min"]), (10, 15))
    def test_unknown_kind(self):
        with self.assertRaises(DrainError):
            thresholds("bogus")
        with self.assertRaises(DrainError):
            thresholds("mention", count=0)
    def test_count_threshold(self):
        items = [{"id": str(i)} for i in range(10)]
        self.assertTrue(drain_decision("open-pr", items, 0)["drain"])
        self.assertFalse(
            drain_decision("open-pr", items[:9], 0)["drain"])
    def test_age_threshold(self):
        self.assertTrue(
            drain_decision("mention", [{"id": "a"}], 15)["drain"])
        self.assertFalse(
            drain_decision("mention", [{"id": "a"}], 14)["drain"])
    def test_empty_never_drains(self):
        self.assertFalse(drain_decision("mention", [], 999)["drain"])
    def test_dedupe(self):
        items = [{"id": "1"}, {"id": "1"}, {"id": "2"}]
        self.assertEqual(len(dedupe_items("ci-failure", items)), 2)
        with self.assertRaises(DrainError):
            dedupe_items("ci-failure", [{"kind": "ci-failure"}])
        with self.assertRaises(DrainError):
            dedupe_items("ci-failure",
                         [{"id": "1", "kind": "mention"}])
    def test_plan_quota_finding(self):
        items = [{"id": str(i)} for i in range(10)]
        plan = drain_plan("new-issue", items, 0)
        self.assertIn("ensure-queue-task", plan["actions"])
        self.assertEqual(plan["findings"],
                         ["quota-forecast-missing"])
        plan2 = drain_plan("new-issue", items, 0,
                           quota_forecast={"pct": 40})
        self.assertEqual(plan2["findings"], [])
    def test_cron_triage(self):
        with self.assertRaises(DrainError):
            classify_cron("sweep", "keep-as-check")
        with self.assertRaises(DrainError):
            classify_cron("sweep", "convert-to-hook")
        triage = cron_triage([
            {"name": "a", "class": "retire"},
            {"name": "b"},
            {"name": "a", "class": "retire"}])
        self.assertEqual(triage["unclassified"], ["b"])
        self.assertEqual(triage["duplicates"], ["a"])
        self.assertFalse(triage["complete"])

if __name__ == "__main__":
    unittest.main()
