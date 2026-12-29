import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))

from rustc_lint_policy_audit import audit_ci_flags, audit_source, audit_workspace


class LintPolicyTest(unittest.TestCase):
    def test_clean_workspace(self):
        self.assertEqual(
            audit_workspace(
                {"crates/a/src/lib.rs": "pub fn f() {}"}, ["-D", "warnings"]
            ),
            [],
        )

    def test_deny_warnings_in_lib_flagged(self):
        self.assertEqual(
            len(audit_source("crates/a/src/lib.rs", "#![deny(warnings)]")), 1
        )

    def test_deny_specific_lint_ok(self):
        self.assertEqual(
            audit_source("crates/a/src/lib.rs", "#![deny(unsafe_code)]"), []
        )

    def test_forbid_warnings_flagged(self):
        self.assertEqual(
            len(audit_source("crates/a/src/lib.rs", "#![forbid(warnings)]")), 1
        )

    def test_no_ci_deny_flagged(self):
        self.assertEqual(len(audit_ci_flags(["--release"])), 1)

    def test_force_warn_alone_ok(self):
        self.assertEqual(audit_ci_flags(["--force-warn=unused_imports"]), [])

    def test_force_warn_with_deny_flagged(self):
        self.assertEqual(
            len(audit_ci_flags(["-D", "warnings", "--force-warn=unused_imports"])), 1
        )

    def test_cap_lints_silences_audit(self):
        self.assertEqual(
            len(
                audit_ci_flags(["--cap-lints", "allow", "--force-warn=unused_imports"])
            ),
            1,
        )


if __name__ == "__main__":
    unittest.main()
