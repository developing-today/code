import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from rng_distribution_guard import check_sampler


class SamplerTests(unittest.TestCase):
    def test_rejection_ok(self):
        self.assertEqual(
            check_sampler("rejection", 6, semantics="exclusive", float_range="[0,1)"),
            [],
        )

    def test_modulo_power_of_two_ok(self):
        self.assertEqual(check_sampler("modulo", 8, semantics="exclusive"), [])

    def test_modulo_bias_named(self):
        self.assertIn(
            "modulo-bias:range-6-not-power-of-two",
            check_sampler("modulo", 6, semantics="exclusive"),
        )

    def test_inclusive_range_counts(self):
        # inclusive bound 7 -> effective range 8, a power of two
        self.assertEqual(check_sampler("modulo", 7, semantics="inclusive"), [])
        self.assertIn(
            "modulo-bias:range-7-not-power-of-two",
            check_sampler("modulo", 7, semantics="exclusive"),
        )

    def test_semantics_undeclared_named(self):
        self.assertTrue(
            any(
                f.startswith("bound-semantics-undeclared")
                for f in check_sampler("rejection", 6)
            )
        )

    def test_invalid_bound_and_method_named(self):
        got = check_sampler("coin-flip", 0, semantics="exclusive")
        self.assertIn("unknown-method:coin-flip", got)
        self.assertIn("invalid-bound:0", got)

    def test_raw_range_too_small_named(self):
        self.assertIn(
            "raw-range-too-small:2^2<6",
            check_sampler("rejection", 6, semantics="exclusive", raw_bits=2),
        )

    def test_float_range_closed_named(self):
        self.assertIn(
            "float-range-not-half-open:[0,1]",
            check_sampler("rejection", 6, semantics="exclusive", float_range="[0,1]"),
        )


if __name__ == "__main__":
    unittest.main()
