import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from pg_fsm_bloat import (
    HEAP_FSM_SQL,
    INDEX_FSM_SQL,
    assert_read_only,  # noqa: E402
    classify_heap,
    classify_index,
)


class TestPgFsm(unittest.TestCase):
    def test_sql_read_only_and_uses_pg_freespace(self):
        for sql in (HEAP_FSM_SQL, INDEX_FSM_SQL):
            assert_read_only(sql)
            self.assertIn("pg_freespace", sql)

    def test_write_sql_rejected(self):
        with self.assertRaises(ValueError):
            assert_read_only("DELETE FROM t")

    def test_fsm_bloat(self):
        r = classify_heap("t", 100_000_000, 20_000_000, 1000, 900, 0)
        self.assertEqual(r["verdict"], "fsm-bloat")

    def test_stale_fsm(self):
        r = classify_heap("t", 100_000_000, 400_000, 1000, 900, 30_000_000)
        self.assertEqual(r["verdict"], "stale-fsm")
        self.assertIn("VACUUM", r["action"])

    def test_normal_free_space(self):
        r = classify_heap("t", 100_000_000, 400_000, 1000, 100, 30_000_000)
        self.assertEqual(r["verdict"], "normal-free-space")

    def test_healthy_and_empty(self):
        self.assertEqual(
            classify_heap("t", 100_000_000, 400_000, 1000, 900, 1_000_000)["verdict"],
            "healthy",
        )
        self.assertEqual(classify_heap("t", 0, 0, 0, 0, 0)["verdict"], "empty")

    def test_index_empty_pages_distinguished(self):
        r = classify_index("idx", 400, 1000)
        self.assertEqual(r["verdict"], "index-empty-pages")
        self.assertIn("REINDEX", r["action"])

    def test_index_healthy(self):
        self.assertEqual(classify_index("idx", 10, 1000)["verdict"], "healthy")


if __name__ == "__main__":
    unittest.main()
