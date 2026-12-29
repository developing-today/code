"""Rust API style lint tests (#27241)."""

import importlib.util
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "check_rust_api_style.py"
spec = importlib.util.spec_from_file_location("check_rust_api_style", SCRIPT)
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)


class AuditTextTest(unittest.TestCase):
    def test_returned_path_without_lifetime_flagged(self):
        hits = mod.audit_text("fn iter(&self) -> Iter<T> { todo!() }\n")
        self.assertEqual(len(hits["returned_borrowed_path"]), 1)

    def test_returned_path_with_underscore_ok(self):
        hits = mod.audit_text("fn iter(&self) -> Iter<'_, T> { todo!() }\n")
        self.assertEqual(hits["returned_borrowed_path"], [])

    def test_box_dyn_param_without_bound_flagged(self):
        hits = mod.audit_text("pub fn run(sink: Box<dyn Sink>) {}\n")
        self.assertEqual(len(hits["dyn_param_bound"]), 1)

    def test_box_dyn_param_with_bound_ok(self):
        for sig in (
            "fn run(sink: Box<dyn Sink + '_>) {}\n",
            "fn run(sink: Box<dyn Sink + 'static>) {}\n",
            "fn run<'a>(sink: Box<dyn Sink + 'a>) {}\n",
        ):
            self.assertEqual(mod.audit_text(sig)["dyn_param_bound"], [], sig)

    def test_ref_dyn_param_needs_no_bound(self):
        # &dyn defaults to the reference lifetime, not 'static.
        hits = mod.audit_text("pub fn run(sink: &dyn Sink) {}\n")
        self.assertEqual(hits["dyn_param_bound"], [])

    def test_private_fn_box_dyn_not_flagged(self):
        hits = mod.audit_text("fn run(sink: Box<dyn Sink>) {}\n")
        self.assertEqual(hits["dyn_param_bound"], [])

    def test_dyn_return_not_param(self):
        hits = mod.audit_text("pub fn make() -> Box<dyn Sink> { todo!() }\n")
        self.assertEqual(hits["dyn_param_bound"], [])


if __name__ == "__main__":
    unittest.main()
