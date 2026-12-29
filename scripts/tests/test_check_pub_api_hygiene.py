"""Pub-API hygiene audit tests (#27319)."""

import importlib.util
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "check_pub_api_hygiene.py"
spec = importlib.util.spec_from_file_location("check_pub_api_hygiene", SCRIPT)
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)


class AuditTextTest(unittest.TestCase):
    def test_sealed_reexport_flagged(self):
        hits = mod.audit_text("pub use crate::sealed::Sealed;\n")
        self.assertEqual(len(hits["sealed_reexport"]), 1)

    def test_sealed_in_private_mod_ok(self):
        hits = mod.audit_text("mod sealed { pub trait Sealed {} }\n")
        self.assertEqual(hits["sealed_reexport"], [])

    def test_unreachable_pub_flagged(self):
        hits = mod.audit_text("mod inner {\n    pub fn f() {}\n}\n")
        self.assertEqual(len(hits["unreachable_pub"]), 1)

    def test_reexported_pub_ok(self):
        hits = mod.audit_text("mod inner {\n    pub fn f() {}\n}\npub use inner::f;\n")
        self.assertEqual(hits["unreachable_pub"], [])

    def test_pub_crate_not_flagged(self):
        hits = mod.audit_text("mod inner {\n    pub(crate) fn f() {}\n}\n")
        self.assertEqual(hits["unreachable_pub"], [])

    def test_private_glob_reexport_flagged(self):
        hits = mod.audit_text("mod inner;\npub use inner::*;\n")
        self.assertEqual(len(hits["private_glob_reexport"]), 1)

    def test_public_glob_ok_and_comments_ignored(self):
        hits = mod.audit_text(
            "pub mod inner;\npub use inner::*;\n// pub use x::Sealed;\n"
        )
        self.assertEqual(hits["private_glob_reexport"], [])
        self.assertEqual(hits["sealed_reexport"], [])


if __name__ == "__main__":
    unittest.main()
