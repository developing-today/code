import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))

from rust_macro_debuginfo_audit import audit_text, evaluate_visualizers


class MacroAuditTests(unittest.TestCase):
    def test_internal_macro_without_collapse_is_violation(self):
        records = audit_text("macro_rules! helper { () => {} }\n")
        self.assertEqual(len(records), 1)
        self.assertFalse(records[0]["exported"])
        self.assertFalse(records[0]["collapse_debuginfo"])

    def test_collapse_yes_accepted(self):
        text = "#[collapse_debuginfo(yes)]\nmacro_rules! helper { () => {} }\n"
        records = audit_text(text)
        self.assertTrue(records[0]["collapse_debuginfo"])

    def test_collapse_internal_accepted_no_rejected(self):
        ok = audit_text(
            "#[collapse_debuginfo(internal)]\nmacro_rules! a { () => {} }\n"
        )
        self.assertTrue(ok[0]["collapse_debuginfo"])
        bad = audit_text(
            "#[collapse_debuginfo(no)]\nmacro_rules! b { () => {} }\n"
        )
        self.assertFalse(bad[0]["collapse_debuginfo"])

    def test_exported_macro_classified(self):
        text = (
            "#[macro_export]\n"
            "#[collapse_debuginfo(yes)]\n"
            "macro_rules! public_api { () => {} }\n"
        )
        records = audit_text(text)
        self.assertTrue(records[0]["exported"])
        self.assertEqual(records[0]["name"], "public_api")

    def test_pub_macro_rules_found(self):
        records = audit_text("pub macro_rules! x { () => {} }\n")
        self.assertEqual(len(records), 1)

    def test_visualizer_decision_decline_without_scripts(self):
        decision = evaluate_visualizers(
            {"visualizer_scripts": [], "visualizer_attrs": 0}
        )
        self.assertEqual(decision["decision"], "decline")

    def test_visualizer_decision_adopt_with_scripts(self):
        decision = evaluate_visualizers(
            {"visualizer_scripts": ["types.natvis"], "visualizer_attrs": 0}
        )
        self.assertEqual(decision["decision"], "adopt")


if __name__ == "__main__":
    unittest.main()
