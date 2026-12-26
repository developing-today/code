import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from pm_aggregator_read_bounds import *


class T(unittest.TestCase):
    def test_page_cap(self):
        p = paginate(28479, 1, 10000)
        self.assertEqual(p.limit, 100)
        self.assertEqual(p.pages, 285)

    def test_page_clamp(self):
        self.assertEqual(paginate(10, 99, 5).offset, 5)

    def test_payload(self):
        self.assertTrue(payload_ok(1000))
        self.assertFalse(payload_ok(6_700_000))

    def test_search_plan(self):
        self.assertFalse(search_plan(indexed=False, per_page=50)[0])
        self.assertTrue(search_plan(indexed=True, per_page=50)[0])
        self.assertFalse(search_plan(indexed=True, per_page=500)[0])

    def test_cold_cache(self):
        self.assertEqual(
            cold_cache_action(cache_warm=True, stale_available=False), "serve"
        )
        self.assertEqual(
            cold_cache_action(cache_warm=False, stale_available=True),
            "serve-stale-rebuild-async",
        )
        self.assertEqual(
            cold_cache_action(cache_warm=False, stale_available=False),
            "serve-empty-rebuild-async",
        )

    def test_targets(self):
        self.assertFalse(targets_met(33.5, 36, 6700000)[0])
        self.assertTrue(targets_met(0.5, 1.0, 100000)[0])

    def test_empty(self):
        self.assertEqual(paginate(0).pages, 1)


if __name__ == "__main__":
    unittest.main()
