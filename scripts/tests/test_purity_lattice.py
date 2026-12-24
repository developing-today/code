import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import purity_lattice as pl  # noqa: E402


class PurityLatticeTest(unittest.TestCase):
    def test_join_is_impurest_part(self):
        self.assertEqual(pl.join("L1", "L4", "L2"), "L4")
        self.assertEqual(pl.join(), "L1")
        self.assertEqual(pl.join("L6", "unscoped_impure"), "unscoped_impure")

    def test_meet_is_common_guarantee(self):
        self.assertEqual(pl.meet("L4", "L2", "L6"), "L2")
        self.assertEqual(pl.meet(), "unscoped_impure")

    def test_ordering_and_parse(self):
        self.assertTrue(pl.leq("L1", "L6"))
        self.assertTrue(pl.leq("L6", "unscoped_impure"))
        self.assertFalse(pl.leq("L3", "L2"))
        with self.assertRaises(ValueError):
            pl.parse("L7")
        self.assertEqual(pl.parse_or_top("bogus"), "unscoped_impure")

    def test_dual_vector(self):
        self.assertEqual(pl.dual_vector(["L1", "L3"], ["L5"]), ("L3", "L5"))
        self.assertEqual(pl.dual_vector([], []), ("L1", "L1"))

    def test_contract_findings(self):
        self.assertEqual(pl.contract_findings(["L3"], ["L5"]), [])
        self.assertTrue(pl.contract_findings(["L6"], ["L2"]))
        self.assertTrue(
            pl.contract_findings(["unscoped_impure"], ["L6"]))

    def test_provider_map_validation_and_fail_closed(self):
        levels = {"clock": "L2", "net": "L5", "typo": "L9"}
        findings = pl.validate_provider_map(levels, required=["clock", "fs"])
        joined = " ".join(findings)
        self.assertIn("fs", joined)
        self.assertIn("typo", joined)
        self.assertEqual(pl.provider_level(levels, "net"), "L5")
        self.assertEqual(pl.provider_level(levels, "mystery"),
                         "unscoped_impure")

    def test_ceiling_findings_sorted(self):
        findings = pl.ceiling_findings(
            {"zeta": "L6", "alpha": "L4", "pure": "L1"}, "L3")
        self.assertEqual(len(findings), 2)
        self.assertIn("alpha", findings[0])
        self.assertIn("zeta", findings[1])
        self.assertEqual(pl.ceiling_findings({"a": "L2"}, "L3"), [])


if __name__ == "__main__":
    unittest.main()
