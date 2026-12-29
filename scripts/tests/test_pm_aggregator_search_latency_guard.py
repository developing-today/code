import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from pm_aggregator_search_latency_guard import validate_budgets

REPORT = {
    "search_p95_ms": 800,
    "registry_twin_bytes": 400_000,
    "query_timeout_ms": 3_000,
    "stale_index_labelled": True,
    "sample_count": 200,
}


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(validate_budgets(REPORT), [])

    def test_33s_search_refused(self):
        self.assertTrue(validate_budgets(dict(REPORT, search_p95_ms=33_000)))

    def test_6_7mb_twin_refused(self):
        self.assertTrue(validate_budgets(dict(REPORT, registry_twin_bytes=6_700_000)))

    def test_unbounded_timeout_refused(self):
        self.assertTrue(validate_budgets(dict(REPORT, query_timeout_ms=60_000)))

    def test_timeout_empty_refused(self):
        self.assertTrue(validate_budgets(dict(REPORT, timeout_returns_empty=True)))

    def test_unlabelled_stale_refused(self):
        self.assertTrue(validate_budgets(dict(REPORT, stale_index_labelled=False)))

    def test_no_samples_refused(self):
        self.assertTrue(validate_budgets(dict(REPORT, sample_count=0)))

    def test_unmeasured_refused(self):
        self.assertTrue(validate_budgets(dict(REPORT, search_p95_ms=None)))


if __name__ == "__main__":
    unittest.main()
