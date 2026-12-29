import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from cold_history_compaction_policy import (
    CompactionError,
    MIN_COLD_AGE_SECONDS,
    cost_ok,
    eligible,
    plan_pass,
)

NOW = MIN_COLD_AGE_SECONDS + 100
MB = 1024 * 1024


def seg(i, mb=32, **kw):
    return {
        "id": f"s{i}",
        "tenant": "t",
        "graph": "g",
        "predicate": "p",
        "subject": "x",
        "seq": i,
        "bytes": mb * MB,
        "signed": True,
        "newest_event_at": 0,
        **kw,
    }


class T(unittest.TestCase):
    def test_hot_or_unsigned_never_eligible(self):
        self.assertFalse(eligible(seg(1, newest_event_at=NOW), NOW))
        self.assertFalse(eligible(seg(1, signed=False), NOW))
        self.assertFalse(eligible(seg(1, sealed=True), NOW))
        self.assertTrue(eligible(seg(1), NOW))

    def test_small_files_merged_not_put_alone(self):
        plan = plan_pass([seg(i) for i in range(4)], NOW)
        self.assertEqual(plan["puts"], 2)
        self.assertEqual([len(g) for g in plan["groups"]], [2, 2])

    def test_groups_never_exceed_max_segment(self):
        plan = plan_pass([seg(i, mb=200) for i in range(3)], NOW)
        self.assertEqual(plan["puts"], 3)

    def test_sort_order_range_readable(self):
        segs = [seg(2, subject="b"), seg(1, subject="a")]
        plan = plan_pass(segs, NOW)
        self.assertEqual(plan["groups"][0], ["s1", "s2"])

    def test_put_budget_refused(self):
        with self.assertRaises(CompactionError):
            plan_pass([seg(i, mb=200) for i in range(5)], NOW, budget_puts=2)
        with self.assertRaises(CompactionError):
            plan_pass([], NOW, budget_puts=0)

    def test_manifest_commits_last(self):
        plan = plan_pass([seg(1, mb=100)], NOW)
        self.assertEqual(plan["commit_order"], ["data_objects", "signed_manifest"])
        self.assertFalse(plan["partial_seal_visible"])

    def test_cost_ceiling(self):
        self.assertTrue(cost_ok(2, 25))
        self.assertFalse(cost_ok(1, 20))
        with self.assertRaises(CompactionError):
            cost_ok(0, 1)


if __name__ == "__main__":
    unittest.main()
