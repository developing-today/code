import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import pg_stat_statements_eviction_check as check  # noqa: E402

S = check.Sample


def codes(findings):
    return {f.code for f in findings}


class EvictionCheckTest(unittest.TestCase):
    def test_rate_over_segment(self):
        samples = [S(0, 100), S(3600, 160)]
        self.assertEqual(check.dealloc_rate_per_hour(samples), 60.0)
        findings = check.assess(samples)
        self.assertIn("dealloc-rate-rising", codes(findings))

    def test_flat_dealloc_is_info_not_alert(self):
        samples = [S(0, 500), S(7200, 500)]
        self.assertEqual(check.dealloc_rate_per_hour(samples), 0.0)
        findings = check.assess(samples)
        self.assertIn("dealloc-flat", codes(findings))
        self.assertNotIn("dealloc-rate-rising", codes(findings))

    def test_reset_starts_new_segment(self):
        # Counter drops at t=3600 (pg_stat_statements_reset): the
        # rate must come from the post-reset segment only, never
        # negative and never spanning the reset.
        samples = [S(0, 10_000), S(1800, 10_500), S(3600, 0), S(7200, 2)]
        self.assertEqual(check.dealloc_rate_per_hour(samples), 2.0)
        # stats_reset change alone also segments.
        samples = [S(0, 100, stats_reset=0), S(3600, 100, stats_reset=9)]
        self.assertIsNone(check.dealloc_rate_per_hour(samples))

    def test_insufficient_samples(self):
        self.assertIsNone(check.dealloc_rate_per_hour([]))
        self.assertIsNone(check.dealloc_rate_per_hour([S(0, 1)]))
        self.assertIn("insufficient-samples", codes(check.assess([S(0, 1)])))

    def test_sizing_guidance(self):
        self.assertEqual(check.recommended_max(100), 5000)
        self.assertEqual(check.recommended_max(4000), 8000)
        self.assertEqual(check.recommended_max(4001), 9000)
        with self.assertRaises(ValueError):
            check.recommended_max(-1)
        findings = check.assess(
            [S(0, 0), S(3600, 0)], max_entries=5000, distinct_queries=6000
        )
        self.assertIn("working-set-exceeds-max", codes(findings))
        findings = check.assess(
            [S(0, 0), S(3600, 0)], max_entries=5000, distinct_queries=4000
        )
        self.assertIn("max-headroom-thin", codes(findings))

    def test_compute_query_id_and_track_validation(self):
        base = [S(0, 0), S(3600, 0)]
        self.assertIn(
            "compute-query-id-off", codes(check.assess(base, compute_query_id="off"))
        )
        self.assertIn(
            "bad-compute-query-id", codes(check.assess(base, compute_query_id="maybe"))
        )
        self.assertIn("track-none", codes(check.assess(base, track="none")))
        self.assertEqual(
            [
                f
                for f in check.assess(base, compute_query_id="on")
                if f.severity == "error"
            ],
            [],
        )

    def test_template_sql_and_alert_rule(self):
        sql = check.health_check_sql()
        self.assertIn("pg_stat_statements_info", sql)
        self.assertIn("dealloc", sql)
        self.assertIn("compute_query_id", sql)
        self.assertIn("pg_stat_statements.max", sql)
        rule = check.alert_rule(5.0)
        self.assertIn("> 5.0", rule["expr"])
        self.assertEqual(rule["alert"], "PgStatStatementsEvicting")

    def test_recent_reset_warns(self):
        samples = [S(0, 0, stats_reset=1000), S(3600, 0, stats_reset=1000)]
        findings = check.assess(samples, now=2000)
        self.assertIn("recent-stats-reset", codes(findings))


if __name__ == "__main__":
    unittest.main()
