import pathlib
import sys
import unittest

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[1]))
from pg_overexplain_runbook import (  # noqa: E402
    RECIPES,
    interpret,
    parse_debug_output,
    render_runbook,
    validate_session,
)


def codes(result):
    return {f["code"] for f in result["findings"]}


class RunbookTest(unittest.TestCase):
    def test_all_recipes_present(self):
        self.assertEqual(
            set(RECIPES),
            {"disabled-nodes", "parallel-safety", "param-ids", "range-table"},
        )

    def test_runbook_contents(self):
        book = render_runbook()
        for needle in (
            "LOAD 'pg_overexplain'",
            "EXPLAIN (DEBUG)",
            "EXPLAIN (RANGE_TABLE)",
            "Disabled Nodes",
            "Parallel Safe",
            "extParam",
            "allParam",
            "#26557",
        ):
            self.assertIn(needle, book)

    def test_valid_session(self):
        result = validate_session(
            [
                "LOAD 'pg_overexplain';",
                "EXPLAIN (DEBUG) SELECT 1;",
                "EXPLAIN (RANGE_TABLE) SELECT * FROM v;",
            ]
        )
        self.assertTrue(result["valid"])

    def test_explain_before_load_refused(self):
        result = validate_session(["EXPLAIN (DEBUG) SELECT 1;"])
        self.assertIn("explain-before-load", codes(result))
        self.assertIn("missing-load", codes(result))

    def test_production_config_refused(self):
        result = validate_session(
            [
                "ALTER SYSTEM SET shared_preload_libraries='pg_overexplain';",
                "LOAD 'pg_overexplain';",
            ]
        )
        self.assertIn("production-config", codes(result))

    def test_parse_debug_output(self):
        parsed = parse_debug_output(
            "Seq Scan\n  Disabled Nodes: Index Scan, Bitmap Heap Scan\n"
            "  Parallel Safe: false\n  extParam: $1 $2\n"
            "  allParam: $1 $2 $3"
        )
        self.assertEqual(parsed["disabled_nodes"], ["Index Scan", "Bitmap Heap Scan"])
        self.assertEqual(parsed["parallel_safe"], [False])
        self.assertEqual(parsed["ext_param"], ["$1", "$2"])

    def test_interpret(self):
        notes = interpret(
            parse_debug_output(
                "  Disabled Nodes: Index Scan\n  Parallel Safe: false\n"
                "  extParam: $1\n  allParam: $1"
            )
        )
        self.assertEqual(len(notes), 3)
        self.assertIn("correlated parameters: $1", notes)


if __name__ == "__main__":
    unittest.main()
