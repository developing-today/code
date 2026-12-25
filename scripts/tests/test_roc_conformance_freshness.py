import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from roc_conformance_freshness import Row, check_freshness

BASE = [Row("a", ("A",), "pure", True), Row("b", ("B",), "pure", False)]


class FreshnessTests(unittest.TestCase):
    def test_identical_is_fresh(self):
        self.assertEqual(check_freshness(BASE, BASE), [])

    def test_unrecorded_package(self):
        cur = BASE + [Row("c", ("C",), "pure", True)]
        self.assertIn("unrecorded-package:c", check_freshness(BASE, cur))

    def test_vanished_package(self):
        self.assertIn("vanished-package:b", check_freshness(BASE, BASE[:1]))

    def test_surface_change(self):
        cur = [Row("a", ("A", "A2"), "pure", True), BASE[1]]
        self.assertIn("surface-changed:a", check_freshness(BASE, cur))

    def test_purity_change(self):
        cur = [Row("a", ("A",), "host", True), BASE[1]]
        self.assertIn("purity-changed:a:pure->host", check_freshness(BASE, cur))

    def test_witness_regression_and_gap_growth(self):
        cur = [Row("a", ("A",), "pure", False), BASE[1]]
        findings = check_freshness(BASE, cur)
        self.assertIn("witness-regressed:a", findings)
        self.assertIn("gap-count-grew:1->2", findings)

    def test_unexpired_waiver_covers_regression(self):
        cur = [Row("a", ("A",), "pure", False), BASE[1]]
        self.assertEqual(
            check_freshness(
                BASE, cur, waivers=[("a", "2027-01-01")], today="2026-12-24"
            ),
            [],
        )

    def test_expired_waiver_and_duplicate_rows(self):
        cur = [Row("a", ("A",), "pure", False), BASE[1]]
        findings = check_freshness(
            BASE, cur, waivers=[("a", "2026-01-01")], today="2026-12-24"
        )
        self.assertIn("witness-regressed:a", findings)
        with self.assertRaises(ValueError):
            check_freshness(BASE + BASE[:1], BASE)


if __name__ == "__main__":
    unittest.main()
