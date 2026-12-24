import pathlib
import sys
import unittest

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[1]))
from postgres_fdw_pushdown_check import (  # noqa: E402
    GUIDE, parse_explain, pushdown_report, validate_options)

PLAN = ("Append\n"
        "  Foreign Scan on ft1\n"
        "    Remote SQL: SELECT id, name FROM t WHERE id > 10\n"
        "  Foreign Scan on ft2\n"
        "    Remote SQL: SELECT id, name FROM t WHERE id > 10")


def codes(result):
    return {f["code"] for f in result["findings"]}


class FdwCheckTest(unittest.TestCase):
    def test_guide_covers_options(self):
        for needle in ("fetch_size", "batch_size", "async_capable",
                       "Remote SQL", "EXPLAIN (VERBOSE)"):
            self.assertIn(needle, GUIDE)

    def test_parse_explain(self):
        parsed = parse_explain(PLAN)
        self.assertEqual(len(parsed["foreign_scans"]), 2)
        self.assertIn("id > 10", parsed["foreign_scans"][0]["remote_sql"])

    def test_pushdown_ok(self):
        self.assertTrue(pushdown_report(PLAN, ["id > 10"])["valid"])

    def test_qual_not_pushed_and_local_filter(self):
        plan = ("Foreign Scan on ft\n"
                "  Remote SQL: SELECT id FROM t\n"
                "  Filter: (id > 10)")
        result = pushdown_report(plan, ["id > 10"])
        self.assertIn("qual-not-pushed", codes(result))
        self.assertIn("local-filter", codes(result))

    def test_no_foreign_scan(self):
        result = pushdown_report("Seq Scan on t")
        self.assertIn("no-foreign-scan", codes(result))

    def test_options_valid_partitioned_async(self):
        result = validate_options(
            {"fetch_size": 500, "batch_size": 10,
             "async_capable": True}, partitioned=True, children=4)
        self.assertTrue(result["valid"])

    def test_options_refused(self):
        self.assertIn("bad-fetch-size",
                      codes(validate_options({"fetch_size": 0})))
        self.assertIn("batch-size-ignored",
                      codes(validate_options({"batch_size": 10},
                                             has_returning=True)))
        self.assertIn("async-without-partition",
                      codes(validate_options({"async_capable": True})))


if __name__ == "__main__":
    unittest.main()
