import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from pg_ios_heap_fetches import (
    assess,
    parse_explain,
    post_etl_step,  # noqa: E402
    recommend_autovacuum,
)

PLAN = (
    "Index Only Scan using idx on t  (cost=0.42..8.44 rows=100 loops=2)\n"
    "  Heap Fetches: 40\n"
)


class TestPgIos(unittest.TestCase):
    def test_parse(self):
        p = parse_explain(PLAN)
        self.assertEqual(p["heap_fetches"], 40)
        self.assertEqual(p["rows"], 200)
        self.assertTrue(p["index_only"])

    def test_parse_rejects_non_ios_plan(self):
        with self.assertRaises(ValueError):
            parse_explain("Seq Scan on t (rows=10 loops=1)")

    def test_healthy(self):
        self.assertEqual(assess("t", 0, 100)["verdict"], "healthy")

    def test_vm_gaps_and_poor(self):
        self.assertEqual(assess("t", 5, 100)["verdict"], "vm-gaps")
        self.assertEqual(assess("t", 40, 100)["verdict"], "vm-poor")

    def test_write_heavy_gets_autovacuum(self):
        r = assess("t", 40, 100, write_heavy=True)
        self.assertIn("autovacuum_vacuum_scale_factor", r["autovacuum"]["sql"])

    def test_autovacuum_scale_by_size(self):
        self.assertEqual(
            recommend_autovacuum("t", 5_000_000)["autovacuum_vacuum_scale_factor"], 0.02
        )
        self.assertEqual(
            recommend_autovacuum("t", 10_000)["autovacuum_vacuum_scale_factor"], 0.05
        )

    def test_unsafe_table_rejected(self):
        with self.assertRaises(ValueError):
            recommend_autovacuum("t; DROP TABLE x")

    def test_post_etl(self):
        self.assertTrue(post_etl_step("t", 50_000)["vacuum_analyze"])
        self.assertFalse(post_etl_step("t", 100)["vacuum_analyze"])


if __name__ == "__main__":
    unittest.main()
