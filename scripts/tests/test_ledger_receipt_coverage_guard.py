import os, sys, unittest

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
from ledger_receipt_coverage_guard import evaluate


def codes(*a):
    return {f["code"] for f in evaluate(*a)}


class T(unittest.TestCase):
    def test_exact(self):
        self.assertEqual(evaluate(["a", "b"], ["b", "a"], 10), [])

    def test_missing(self):
        self.assertEqual(codes(["a", "b"], ["a"], 10), {"missing-receipt"})

    def test_extra(self):
        self.assertEqual(codes(["a"], ["a", "z"], 10), {"extra-receipt"})

    def test_duplicate(self):
        self.assertEqual(codes(["a"], ["a", "a"], 10), {"duplicate-receipt"})

    def test_headroom_low(self):
        self.assertEqual(codes(["a"], ["a"], 2450), {"ceiling-headroom-low"})

    def test_headroom_boundary_ok(self):
        self.assertEqual(evaluate(["a"], ["a"], 2400), [])

    def test_ceiling_exceeded(self):
        self.assertEqual(codes(["a"], ["a"], 2500), {"ceiling-exceeded"})

    def test_empty_expected(self):
        self.assertEqual(evaluate([], [], 0), [])

    def test_combined(self):
        self.assertEqual(
            codes(["a", "b"], ["a", "a", "z"], 2499),
            {
                "missing-receipt",
                "extra-receipt",
                "duplicate-receipt",
                "ceiling-headroom-low",
            },
        )


if __name__ == "__main__":
    unittest.main()
