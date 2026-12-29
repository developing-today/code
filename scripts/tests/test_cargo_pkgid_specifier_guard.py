import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from cargo_pkgid_specifier_guard import audit_source, check_specifier


class PkgidSpecifierGuardTest(unittest.TestCase):
    def test_full_pin_ok(self):
        self.assertEqual(check_specifier("serde@1.0.219"), [])

    def test_url_fragment_pin_ok(self):
        self.assertEqual(
            check_specifier(
                "registry+https://github.com/rust-lang/crates.io-index#serde@1.0.219"
            ),
            [],
        )

    def test_bare_name_ambiguous(self):
        self.assertEqual(len(check_specifier("serde")), 1)

    def test_partial_version_ambiguous(self):
        findings = check_specifier("serde:1.0")
        self.assertTrue(any("partial" in f for f in findings))

    def test_non_semver_version_flagged(self):
        self.assertTrue(check_specifier("serde@latest"))

    def test_empty_specifier_flagged(self):
        self.assertTrue(check_specifier("  "))

    def test_adhoc_cargo_toml_parse_flagged(self):
        findings = audit_source("v=$(grep '^version' Cargo.toml)\n")
        self.assertEqual(len(findings), 1)

    def test_pkgid_bare_name_in_script_flagged(self):
        findings = audit_source("cargo pkgid serde\n")
        self.assertEqual(len(findings), 1)
        self.assertEqual(audit_source("cargo pkgid serde@1.0.219\n"), [])


if __name__ == "__main__":
    unittest.main()
