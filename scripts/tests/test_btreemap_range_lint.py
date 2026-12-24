import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from btreemap_range_lint import (EXCLUDED, INCLUDED, UNBOUNDED, LintError,
                                 is_empty_range, lint_rust_source,
                                 validate_range_bounds)


class BTreeMapRangeTests(unittest.TestCase):
    def test_well_ordered_ok(self):
        self.assertTrue(validate_range_bounds((INCLUDED, "a"),
                                              (EXCLUDED, "b")))

    def test_unbounded_ok(self):
        self.assertTrue(validate_range_bounds((UNBOUNDED, None),
                                              (EXCLUDED, "a")))
        self.assertTrue(validate_range_bounds((EXCLUDED, "a"),
                                              (UNBOUNDED, None)))

    def test_inverted_panics(self):
        with self.assertRaises(LintError):
            validate_range_bounds((INCLUDED, "b"), (INCLUDED, "a"))

    def test_equal_excluded_pair_panics(self):
        with self.assertRaises(LintError):
            validate_range_bounds((EXCLUDED, "a"), (EXCLUDED, "a"))

    def test_equal_mixed_is_empty_not_panic(self):
        self.assertTrue(is_empty_range((INCLUDED, "a"), (EXCLUDED, "a")))
        self.assertTrue(is_empty_range((EXCLUDED, "a"), (INCLUDED, "a")))
        self.assertFalse(is_empty_range((INCLUDED, "a"), (INCLUDED, "a")))

    def test_malformed_bounds_rejected(self):
        for bad in (("sideways", "a"), (UNBOUNDED, "a"), (INCLUDED, None)):
            with self.assertRaises(LintError, msg=str(bad)):
                validate_range_bounds(bad, (UNBOUNDED, None))

    def test_allocating_bounds_flagged(self):
        src = 'let r = m.range(String::from("a")..String::from("b"));'
        self.assertEqual(len(lint_rust_source(src)), 1)
        self.assertEqual(
            len(lint_rust_source('m.range(prefix.to_string()..)')), 1)
        self.assertEqual(
            len(lint_rust_source('m.range(format!("{p}..")..)')), 1)

    def test_borrowed_bounds_clean(self):
        src = "m.range((Bound::Included(prefix), Bound::Excluded(end)))"
        self.assertEqual(lint_rust_source(src), [])


if __name__ == "__main__":
    unittest.main()
