import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from roc_provenance_coverage import Receipt, check_coverage

DIGEST = "a" * 64
SRC = "b" * 64


def good(module, digest=DIGEST):
    return Receipt(module, 2, "0.0.1", digest, SRC)


class CoverageTests(unittest.TestCase):
    def test_full_schema2_coverage(self):
        self.assertEqual(check_coverage(["a", "b"], [good("a"), good("b")]),
                         ([], []))

    def test_unstamped_is_violation(self):
        violations, _ = check_coverage(["a"], [])
        self.assertEqual(violations, ["unstamped:a"])

    def test_schema1_is_named_debt_not_pass(self):
        violations, debt = check_coverage(["a"], [Receipt("a", 1)])
        self.assertEqual(violations, [])
        self.assertEqual(debt, ["schema1-debt:a"])

    def test_unknown_schema(self):
        violations, _ = check_coverage(["a"], [Receipt("a", 3)])
        self.assertEqual(violations, ["unknown-schema:a:3"])

    def test_missing_version_and_bad_digests(self):
        bad = Receipt("a", 2, "", "xyz", "short")
        violations, _ = check_coverage(["a"], [bad])
        self.assertEqual(violations, ["bad-compiler-digest:a",
                                      "bad-source-sha256:a",
                                      "no-compiler-version:a"])

    def test_mixed_compiler_digests(self):
        violations, _ = check_coverage(
            ["a", "b"], [good("a"), good("b", digest="c" * 64)])
        self.assertEqual(violations, ["mixed-compiler-digests:2"])

    def test_orphan_receipt(self):
        violations, _ = check_coverage(["a"], [good("a"), good("ghost")])
        self.assertEqual(violations, ["orphan-receipt:ghost"])

    def test_duplicate_receipt_rejected(self):
        with self.assertRaises(ValueError):
            check_coverage(["a"], [good("a"), good("a")])


if __name__ == "__main__":
    unittest.main()
