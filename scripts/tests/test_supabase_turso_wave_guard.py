import copy
import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from supabase_turso_wave_guard import check  # noqa: E402

OK = {
    "classification": {
        "keep": ["agent.tasks"],
        "turso": ["public.notes"],
        "d1_pilot": ["public.decision_log"],
        "retire": ["mirror_history_x"],
    },
    "wave_tables": ["public.notes"],
    "parity": {
        "public.notes": {
            "count_match": True,
            "sum_id_match": True,
            "content_samples": True,
        }
    },
    "cutover_tables": ["public.notes"],
    "shadow_first": True,
    "rollback_point_back": True,
    "retire_drops": [
        {"table": "mirror_history_x", "archived": True, "listed_before_execution": True}
    ],
}


class TestWave(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(check(copy.deepcopy(OK)), [])

    def test_double_classified(self):
        r = copy.deepcopy(OK)
        r["classification"]["turso"].append("agent.tasks")
        self.assertTrue(any("twice" in f for f in check(r)))

    def test_keep_in_wave(self):
        r = copy.deepcopy(OK)
        r["wave_tables"] = ["agent.tasks"]
        self.assertTrue(any("KEEP" in f for f in check(r)))

    def test_d1_in_wave(self):
        r = copy.deepcopy(OK)
        r["wave_tables"] = ["public.decision_log"]
        self.assertTrue(any("D1-pilot" in f for f in check(r)))

    def test_parity_gaps(self):
        r = copy.deepcopy(OK)
        r["parity"]["public.notes"] = {"count_match": True}
        self.assertEqual(len(check(r)), 2)

    def test_cutover_without_parity(self):
        r = copy.deepcopy(OK)
        r["parity"] = {}
        self.assertTrue(any("without parity" in f for f in check(r)))

    def test_no_shadow_or_rollback(self):
        r = copy.deepcopy(OK)
        r["shadow_first"] = False
        r["rollback_point_back"] = False
        self.assertEqual(len(check(r)), 2)

    def test_retire_drop_unlisted_unarchived(self):
        r = copy.deepcopy(OK)
        r["retire_drops"] = [{"table": "mirror_history_x"}]
        self.assertEqual(len(check(r)), 2)


if __name__ == "__main__":
    unittest.main()
