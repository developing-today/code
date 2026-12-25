"""ABNF case-rule tests (#27189)."""

import importlib.util
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "abnf_case.py"
spec = importlib.util.spec_from_file_location("abnf_case", SCRIPT)
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)


class AbnfCaseTest(unittest.TestCase):
    def test_bare_literal_is_case_insensitive(self):
        self.assertTrue(mod.matches('"abc"', "ABC"))
        self.assertTrue(mod.matches('"AbC"', "aBc"))
        self.assertFalse(mod.matches('"abc"', "abd"))

    def test_percent_s_is_case_sensitive(self):
        self.assertTrue(mod.matches('%s"abc"', "abc"))
        self.assertFalse(mod.matches('%s"abc"', "ABC"))
        self.assertTrue(mod.matches('%S"aBc"', "aBc"))

    def test_percent_i_states_default(self):
        self.assertTrue(mod.matches('%i"abc"', "AbC"))

    def test_prefix_consumption_and_length(self):
        self.assertEqual(mod.match_prefix('"GET"', "get /"), 3)
        self.assertIsNone(mod.match_prefix('"GET"', "ge"))
        self.assertIsNone(mod.match_prefix('%s"GET"', "get /"))

    def test_intent_mismatch_reported(self):
        self.assertTrue(mod.check_intent('"abc"', case_sensitive=True))
        self.assertEqual(mod.check_intent('%s"abc"', case_sensitive=True), [])
        self.assertTrue(mod.check_intent('%s"abc"', case_sensitive=False))
        self.assertEqual(mod.check_intent('"abc"', case_sensitive=False), [])

    def test_incremental_alternatives_aggregate(self):
        rules, errors = mod.aggregate_rules(
            ['method = "GET" / "POST"', 'Method =/ "PUT"', "; comment", ""]
        )
        self.assertEqual(errors, [])
        self.assertEqual(rules["method"], ['"GET" / "POST"', '"PUT"'])

    def test_incremental_without_base_and_redefinition_error(self):
        _, errors = mod.aggregate_rules(['x =/ "a"'])
        self.assertEqual(len(errors), 1)
        _, errors = mod.aggregate_rules(['x = "a"', 'x = "b"'])
        self.assertEqual(len(errors), 1)

    def test_bad_literal_rejected(self):
        with self.assertRaises(ValueError):
            mod.parse_literal("abc")


if __name__ == "__main__":
    unittest.main()
