import copy
import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import ranking_stats_privacy_guard as guard


class RankingStatsGuardTest(unittest.TestCase):
    def plan(self):
        return copy.deepcopy(guard.GOOD_PLAN)

    def test_good_plan_clean(self):
        self.assertEqual(guard.evaluate(self.plan()), [])

    def test_shared_mode_refused_for_strict(self):
        p = self.plan()
        p["strict_profile_stats_mode"] = "shared"
        self.assertTrue(any("strict" in f for f in guard.evaluate(p)))

    def test_private_rows_in_shared_stats_refused(self):
        p = self.plan()
        p["private_rows_in_shared_statistics"] = True
        self.assertTrue(any("private rows" in f for f in guard.evaluate(p)))

    def test_private_only_diff_test_required(self):
        p = self.plan()
        p["private_only_corpus_diff_test"] = False
        self.assertTrue(any("differing only" in f for f in guard.evaluate(p)))

    def test_ranking_invariance_required(self):
        p = self.plan()
        p["visible_ranking_invariant_under_private_rows"] = False
        self.assertTrue(any("invariant" in f for f in guard.evaluate(p)))

    def test_public_weighting_must_be_versioned(self):
        p = self.plan()
        p["strict_profile_stats_mode"] = "versioned-public"
        p["public_weighting_versioned"] = False
        self.assertTrue(any("versioned" in f for f in guard.evaluate(p)))

    def test_partitions_follow_scope(self):
        p = self.plan()
        p["strict_profile_stats_mode"] = "partitioned"
        p["partitions_follow_authorization_scope"] = False
        self.assertTrue(any("partitions" in f for f in guard.evaluate(p)))

    def test_private_frequencies_not_exposed(self):
        p = self.plan()
        p["private_term_frequencies_exposed"] = True
        self.assertTrue(any("frequencies" in f for f in guard.evaluate(p)))


if __name__ == "__main__":
    unittest.main()
