import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from pg_aios_diagnostics_check import (
    classify_bottleneck,
    evaluate_snapshot,
    main,
    validate_scenario,
    WORKED_SCENARIO,
)


class T(unittest.TestCase):
    def test_worked_scenario_valid(self):
        r = validate_scenario(WORKED_SCENARIO)
        self.assertTrue(r["valid"])
        self.assertEqual(r["bottleneck"], "worker-bound")

    def test_sync_fallback(self):
        self.assertEqual(classify_bottleneck({"io_method": "sync"}), "sync-fallback")

    def test_concurrency_bound(self):
        s = {
            "io_method": "io_uring",
            "io_max_concurrency": 8,
            "in_flight": 8,
            "queued": 2,
        }
        self.assertEqual(classify_bottleneck(s), "concurrency-bound")

    def test_unknown_method(self):
        self.assertEqual(
            evaluate_snapshot({"io_method": "bogus"})[0]["code"], "unknown-io-method"
        )

    def test_over_concurrency(self):
        s = {"io_method": "io_uring", "io_max_concurrency": 4, "in_flight": 9}
        self.assertIn("over-concurrency", [f["code"] for f in evaluate_snapshot(s)])

    def test_worker_without_workers(self):
        s = {"io_method": "worker", "io_workers": 0}
        self.assertIn(
            "worker-without-workers", [f["code"] for f in evaluate_snapshot(s)]
        )

    def test_main(self):
        self.assertEqual(main(), 0)


if __name__ == "__main__":
    unittest.main()
