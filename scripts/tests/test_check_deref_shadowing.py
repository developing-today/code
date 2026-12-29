"""Deref shadowing lint tests (#27287)."""

import importlib.util
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "check_deref_shadowing.py"
spec = importlib.util.spec_from_file_location("check_deref_shadowing", SCRIPT)
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)

WRAPPER = """
struct Wrap(String);
impl std::ops::Deref for Wrap {
    type Target = String;
    fn deref(&self) -> &String { &self.0 }
}
impl Wrap {
    pub fn clone(&self) -> Self { Wrap(self.0.clone()) }
    pub fn len(&self) -> usize { self.0.len() }
}
"""


class AuditTextTest(unittest.TestCase):
    def test_shadow_method_flagged(self):
        hits = mod.audit_text(WRAPPER)
        self.assertEqual(len(hits["deref_shadow"]), 1)
        self.assertIn("Wrap::clone", hits["deref_shadow"][0])

    def test_no_deref_no_shadow(self):
        hits = mod.audit_text(
            "struct A;\nimpl A { pub fn clone(&self) -> Self { A } }\n"
        )
        self.assertEqual(hits["deref_shadow"], [])

    def test_dyn_inherent_flagged(self):
        hits = mod.audit_text("impl dyn Speak {\n    pub fn clone(&self) {}\n}\n")
        self.assertEqual(len(hits["dyn_inherent"]), 1)

    def test_arc_clone_style_flagged(self):
        hits = mod.audit_text(
            "let b = state_arc.clone();\nlet c = Arc::clone(&state_arc);\n"
        )
        self.assertEqual(len(hits["arc_rc_clone"]), 1)

    def test_plain_clone_ok(self):
        hits = mod.audit_text("let b = name.clone();\n")
        self.assertEqual(hits["arc_rc_clone"], [])


if __name__ == "__main__":
    unittest.main()
