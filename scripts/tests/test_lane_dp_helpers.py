import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))

import atlas_migration_audit as ama
import closure_audit_classify as cac
import pool_ab_test as pab
import quota_forecast as qf


def tasks(arm, n, kind="fix", effort="s"):
    return [{"arm": arm, "kind": kind, "effort": effort}] * n


def results(n, done, wall=100, tokens=1000, stalls=0, rework=False):
    return [
        {
            "completed": i < done,
            "wall_s": wall,
            "tokens": tokens,
            "stalls": stalls,
            "rework_48h": rework,
        }
        for i in range(n)
    ]


class PoolAb(unittest.TestCase):
    def test_valid_batch(self):
        self.assertEqual(pab.validate_batch(tasks("a", 6) + tasks("b", 6)), [])

    def test_thin_and_mixed(self):
        problems = pab.validate_batch(tasks("a", 2) + tasks("b", 6))
        self.assertTrue(any("minimum" in p for p in problems))
        problems = pab.validate_batch(tasks("a", 3) + tasks("b", 3, kind="feature"))
        self.assertTrue(any("not comparable" in p for p in problems))

    def test_aggregate(self):
        agg = pab.aggregate_arm(results(4, 3, stalls=1))
        self.assertEqual(agg["completion_rate"], 0.75)
        self.assertEqual(agg["median_wall_s"], 100)
        self.assertEqual(agg["stalls_per_task"], 1.0)

    def test_verdict_thin_never_recommends(self):
        v = pab.verdict(
            pab.aggregate_arm(results(3, 3)), pab.aggregate_arm(results(3, 1))
        )
        self.assertEqual(v["verdict"], "lean-candidate")
        self.assertFalse(v["recommend"])

    def test_verdict_recommendable(self):
        v = pab.verdict(
            pab.aggregate_arm(results(6, 6, wall=50)),
            pab.aggregate_arm(results(6, 3, wall=100)),
        )
        self.assertEqual(v["verdict"], "candidate")
        self.assertTrue(v["recommend"])


class AtlasMigration(unittest.TestCase):
    def test_migrated_and_missing(self):
        rows = ama.audit(["pkgs/atlas-search/atlas_search.py"])
        by_item = {r["item"]: r for r in rows}
        self.assertEqual(by_item["atlas_search.py"]["status"], "migrated")
        self.assertTrue(by_item["atlas_search.py"]["retire_outside"])
        self.assertEqual(by_item["swap-2026-11-03"]["status"], "archive")
        self.assertFalse(by_item["embed_pass3.py"]["retire_outside"])

    def test_missing_destination_blocks(self):
        rows = ama.audit([])
        s = ama.summary(rows)
        self.assertIn("atlas_search.py", s["blocking"])
        self.assertFalse(s["complete"])


class ClosureAudit(unittest.TestCase):
    def test_classes(self):
        self.assertEqual(cac.classify_closure("not_planned"), "disposition")
        self.assertEqual(
            cac.classify_closure("completed", timeline_merged_pr=True),
            "legitimate-linked",
        )
        self.assertEqual(
            cac.classify_closure(
                "completed", comments=["Agent note: landed in abc1234def"]
            ),
            "legitimate-by-record",
        )
        self.assertEqual(cac.classify_closure("completed"), "no-evidence")

    def test_branch_and_tranche(self):
        self.assertEqual(cac.classify_branch(False, 3, 5), "unmerged-with-commits")
        self.assertEqual(cac.classify_branch(True, 0, 5), "merged")
        s = cac.tranche_summary(
            ["legitimate-linked", "no-evidence", "disposition", "legitimate-by-record"]
        )
        self.assertEqual(s["legitimate_rate"], 0.5)
        self.assertEqual(s["needs_read"], 1)


class QuotaForecast(unittest.TestCase):
    def test_exhaustion_and_spike(self):
        self.assertEqual(qf.exhaustion_hours(50, 5), 10)
        self.assertIsNone(qf.exhaustion_hours(50, 0))
        self.assertEqual(qf.spike_factor(10), 1.2)
        self.assertEqual(qf.spike_factor(0), 1.0)

    def test_format_and_downtime(self):
        self.assertIn("hours", qf.format_range(5, 9))
        self.assertIn("days", qf.format_range(60, 90))
        self.assertEqual(qf.downtime_window([(0, 10), (5, 20)]), (5, 10))
        self.assertIsNone(qf.downtime_window([(0, 5), (6, 9)]))

    def test_scoring(self):
        s = qf.score_prediction(5, 9, 7)
        self.assertTrue(s["hit"])
        acc = qf.accuracy([s, qf.score_prediction(5, 9, 20)])
        self.assertEqual(acc["hit_rate"], 0.5)


if __name__ == "__main__":
    unittest.main()
