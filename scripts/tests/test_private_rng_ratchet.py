import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from private_rng_ratchet import check_ratchet

BASE = {
    "named_xorshift": {"go": 1},
    "private_lcg": {"chess": 2},
    "private_splitmix": {"dice": 1},
}


class RatchetTests(unittest.TestCase):
    def test_identical_holds(self):
        self.assertEqual(check_ratchet(BASE, BASE), ([], []))

    def test_growth_named(self):
        cur = {**BASE, "private_lcg": {"chess": 3}}
        findings, _ = check_ratchet(BASE, cur)
        self.assertIn("grew:private_lcg:chess:2->3", findings)
        self.assertIn("total-grew:private_lcg:2->3", findings)

    def test_new_app_even_if_total_holds(self):
        cur = {**BASE, "private_lcg": {"chess": 1, "bridge": 1}}
        findings, _ = check_ratchet(BASE, cur)
        self.assertIn("new-app:private_lcg:bridge", findings)

    def test_shrink_reported_for_tightening(self):
        cur = {**BASE, "private_lcg": {"chess": 1}}
        findings, shrinks = check_ratchet(BASE, cur)
        self.assertEqual(findings, [])
        self.assertIn("shrank:private_lcg:chess:2->1", shrinks)

    def test_fully_migrated_app(self):
        cur = {k: v for k, v in BASE.items() if k != "private_splitmix"}
        findings, shrinks = check_ratchet(BASE, cur)
        self.assertEqual(findings, [])
        self.assertIn("migrated:private_splitmix:dice:1->0", shrinks)

    def test_test_context_never_counts(self):
        cur = {**BASE, "test_context_hits": 99}
        self.assertEqual(check_ratchet(BASE, cur), ([], []))

    def test_unknown_kind_fails_closed(self):
        findings, _ = check_ratchet(BASE, {**BASE, "mersenne": {"x": 1}})
        self.assertIn("unknown-kind:mersenne", findings)

    def test_zero_hit_new_app_is_not_a_finding(self):
        cur = {**BASE, "private_lcg": {"chess": 2, "bridge": 0}}
        self.assertEqual(check_ratchet(BASE, cur), ([], []))


if __name__ == "__main__":
    unittest.main()
