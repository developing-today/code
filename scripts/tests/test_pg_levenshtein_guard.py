"""Length-guarded levenshtein tests (#25940)."""

import importlib.util
import sys
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "pg_levenshtein_guard.py"
spec = importlib.util.spec_from_file_location("pg_levenshtein_guard", SCRIPT)
mod = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = mod
spec.loader.exec_module(mod)


class GuardTest(unittest.TestCase):
    def test_255_boundary_ok_256_rejected(self):
        self.assertEqual(len(mod.guard_input("x" * 255)), 255)
        with self.assertRaises(ValueError):
            mod.guard_input("x" * 256)

    def test_truncate_rule_is_explicit(self):
        self.assertEqual(len(mod.guard_input("x" * 300, rule="truncate")), 255)
        with self.assertRaises(ValueError):
            mod.guard_input("x" * 300, rule="ignore")

    def test_distance_within_bound(self):
        self.assertEqual(mod.levenshtein_less_equal("kitten", "sitting", 3), 3)
        self.assertEqual(mod.levenshtein_less_equal("same", "same", 0), 0)

    def test_distance_over_bound_returns_sentinel(self):
        self.assertEqual(mod.levenshtein_less_equal("kitten", "sitting", 2), 3)
        self.assertEqual(mod.levenshtein_less_equal("a", "abcdef", 2), 3)

    def test_long_field_row_rejected_not_runtime_error(self):
        with self.assertRaises(ValueError):
            mod.levenshtein_less_equal("x" * 256, "x", 3)

    def test_query_prefilters_with_pg_trgm_and_length(self):
        sql = mod.build_query("docs", "title")
        self.assertIn("title % $1", sql)
        self.assertIn("length(title) <= 255", sql)
        self.assertIn("levenshtein_less_equal(title, $1, $2)", sql)
        with self.assertRaises(ValueError):
            mod.build_query("docs; DROP TABLE docs", "title")


if __name__ == "__main__":
    unittest.main()
