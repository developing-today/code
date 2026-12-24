"""RPIT precise-capturing audit tests (#26583)."""
import importlib.util
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "rust_rpit_capture_audit.py"
spec = importlib.util.spec_from_file_location("rust_rpit_capture_audit", SCRIPT)
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)

P = Path("pkgs/x/src/lib.rs")


class AnalyzeTest(unittest.TestCase):
    def test_non_rpit_ignored(self):
        self.assertIsNone(mod.analyze_signature("fn f<'a>(x: &'a u8) -> u8"))

    def test_single_lifetime_not_candidate(self):
        r = mod.analyze_signature("fn f<'a>(x: &'a u8) -> impl Copy + 'a")
        self.assertFalse(r["precise"])
        self.assertFalse(r["overcapture_candidate"])
        self.assertEqual(r["errors"], [])

    def test_multi_lifetime_without_use_is_candidate(self):
        r = mod.analyze_signature(
            "fn f<'a, 'b>(x: &'a u8, y: &'b u8) -> impl Copy")
        self.assertTrue(r["overcapture_candidate"])
        self.assertEqual(r["declared"], ["'a", "'b"])

    def test_precise_use_subset(self):
        r = mod.analyze_signature(
            "fn f<'a, 'b>(x: &'a u8, y: &'b u8) -> impl Copy + use<'a>")
        self.assertTrue(r["precise"])
        self.assertFalse(r["overcapture_candidate"])
        self.assertEqual(r["used"], ["'a"])
        self.assertEqual(r["errors"], [])

    def test_use_undeclared_lifetime_flagged(self):
        r = mod.analyze_signature(
            "fn f<'a>(x: &'a u8) -> impl Copy + use<'z>")
        self.assertEqual(len(r["errors"]), 1)
        self.assertIn("'z", r["errors"][0])

    def test_use_static_allowed(self):
        r = mod.analyze_signature("fn f() -> impl Copy + use<'static>")
        self.assertEqual(r["errors"], [])

    def test_self_lifetime_in_scope(self):
        r = mod.analyze_signature(
            "fn get<'a>(&self, x: &'a u8) -> impl Copy")
        self.assertIn("'self", r["declared"])
        self.assertTrue(r["overcapture_candidate"])


class AuditSourceTest(unittest.TestCase):
    def test_comment_mention_ignored(self):
        src = "// fn f<'a, 'b>() -> impl Copy\nfn g() {}\n"
        findings, errors = mod.audit_rust_source(P, src)
        self.assertEqual(findings, [])
        self.assertEqual(errors, [])

    def test_error_reported_with_path(self):
        src = "fn f<'a>(x: &'a u8) -> impl Copy + use<'q> { todo!() }"
        findings, errors = mod.audit_rust_source(P, src)
        self.assertEqual(len(findings), 1)
        self.assertEqual(len(errors), 1)
        self.assertIn("#26583", errors[0])


if __name__ == "__main__":
    unittest.main()
