import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from atlas_benchmark_harness_guard import evaluate

OK = {
    "stores": ["d1", "r2", "laptop-redb", "laptop-turso"],
    "shard_levels": [1, 8, 64],
    "dataset_sizes": ["10MB", "1GB", "10GB"],
    "reports_latency": True,
    "reports_economics": True,
    "oracle": {
        "workload": "mixed-read-write",
        "dataset_sizes": ["10MB", "1GB"],
        "metrics": ["p50", "p99", "cost-per-tenant"],
    },
    "results_recorded": True,
    "placement_findings": True,
    "cross_linked_9135": True,
    "duplicates_9092": False,
    "open_questions_silently_settled": False,
}


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(evaluate(OK), [])

    def test_store_matrix(self):
        self.assertIn(
            "store-matrix-incomplete", evaluate(dict(OK, stores=["d1", "r2"]))
        )

    def test_shard_dimension(self):
        self.assertIn("shard-dimension-missing", evaluate(dict(OK, shard_levels=[1])))

    def test_growth_dimension(self):
        self.assertIn(
            "growth-dimension-missing", evaluate(dict(OK, dataset_sizes=["10MB"]))
        )

    def test_reporting(self):
        self.assertIn("latency-not-reported", evaluate(dict(OK, reports_latency=False)))
        self.assertIn(
            "economics-not-reported", evaluate(dict(OK, reports_economics=False))
        )

    def test_oracle(self):
        self.assertIn("oracle-unnamed", evaluate(dict(OK, oracle={})))
        self.assertIn("oracle-unnamed", evaluate(dict(OK, oracle={"workload": "w"})))

    def test_results_and_crosslink(self):
        self.assertIn(
            "results-not-recorded", evaluate(dict(OK, results_recorded=False))
        )
        self.assertIn(
            "placement-findings-not-cross-linked",
            evaluate(dict(OK, cross_linked_9135=False)),
        )

    def test_duplicate_and_silent(self):
        self.assertIn("duplicates-atlas-9092", evaluate(dict(OK, duplicates_9092=True)))
        self.assertIn(
            "open-question-silently-settled",
            evaluate(dict(OK, open_questions_silently_settled=True)),
        )


if __name__ == "__main__":
    unittest.main()
