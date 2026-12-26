import pathlib, sys, unittest

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[1]))
from rust_deny_warnings_audit import (
    audit_crate,
    audit_ci,
    crate_root_attrs,
    force_warn_audit_command,
)


class T(unittest.TestCase):
    def test_attrs(self):
        a = crate_root_attrs("#![deny(unsafe_code, missing_docs)]\n")
        self.assertEqual(a["deny"], ["unsafe_code", "missing_docs"])

    def test_specific_deny_ok(self):
        self.assertEqual(audit_crate("x", "#![deny(unsafe_code)]"), [])

    def test_library_deny_warnings(self):
        f = audit_crate("x", "#![deny(warnings)]")
        self.assertTrue(any("library" in x for x in f))

    def test_binary_deny_warnings(self):
        f = audit_crate("x", "#![deny(warnings)]", library=False)
        self.assertTrue(any("binary" in x for x in f))

    def test_warn_warnings_redundant(self):
        self.assertTrue(audit_crate("x", "#![warn(warnings)]"))

    def test_ci_gate_ok(self):
        self.assertEqual(audit_ci("cargo clippy -- -D warnings"), [])

    def test_ci_mixed_force_warn(self):
        self.assertTrue(
            audit_ci("RUSTFLAGS='--force-warn warnings' cargo clippy -- -D warnings")
        )

    def test_force_warn_command(self):
        self.assertIn("--force-warn", force_warn_audit_command("a-b"))
        with self.assertRaises(ValueError):
            force_warn_audit_command("a; rm -rf /")


if __name__ == "__main__":
    unittest.main()
