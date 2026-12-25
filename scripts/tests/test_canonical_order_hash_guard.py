import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from canonical_order_hash_guard import evaluate, OK


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(evaluate(OK), [])

    def test_1(self):
        self.assertIn(
            "order-not-canonical",
            evaluate(dict(OK, **{"canonical_order_defined": False})),
        )

    def test_2(self):
        self.assertIn(
            "tie-break-nondeterministic",
            evaluate(dict(OK, **{"tie_break_deterministic": False})),
        )

    def test_3(self):
        self.assertIn(
            "hash-version-unpinned",
            evaluate(dict(OK, **{"hash_version_pinned": False})),
        )

    def test_4(self):
        self.assertIn(
            "cross-target-hash-diverges",
            evaluate(dict(OK, **{"cross_target_hash_equal": False})),
        )

    def test_5(self):
        self.assertIn(
            "divergence-unnamed", evaluate(dict(OK, **{"divergence_named": False}))
        )

    def test_6(self):
        self.assertIn(
            "locale-dependent-order",
            evaluate(dict(OK, **{"locale_independent": False})),
        )

    def test_7(self):
        self.assertIn(
            "float-order-dependence",
            evaluate(dict(OK, **{"float_order_dependence": True})),
        )


if __name__ == "__main__":
    unittest.main()
