import sys, pathlib, unittest
from datetime import date

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent.parent))
from cargo_tree_duplicates_guard import *

REPORT = "syn v1.0.109\n├── a v0.1.0\nsyn v2.0.60\n└── b v0.2.0\nserde v1.0.219\n"


class T(unittest.TestCase):
    def test_parse_heads_only(self):
        self.assertEqual(
            parse_duplicates(REPORT),
            {"serde": ["1.0.219"], "syn": ["1.0.109", "2.0.60"]},
        )

    def test_duplicate_is_finding(self):
        findings = audit_duplicates(REPORT)
        self.assertEqual(len(findings), 1)
        self.assertIn("syn", findings[0])

    def test_single_version_clean(self):
        self.assertEqual(audit_duplicates("serde v1.0.219\n"), [])

    def test_allowlist_with_reason_and_expiry(self):
        allow = {"syn": {"reason": "proc-macro pin", "expires": "2027-01-01"}}
        self.assertEqual(audit_duplicates(REPORT, allow, today=date(2026, 12, 24)), [])

    def test_expired_allowlist_finding(self):
        allow = {"syn": {"reason": "old", "expires": "2026-01-01"}}
        findings = audit_duplicates(REPORT, allow, today=date(2026, 12, 24))
        self.assertEqual(len(findings), 1)
        self.assertIn("expired", findings[0])

    def test_unexplained_allowlist_finding(self):
        allow = {"syn": {"expires": "2027-01-01"}}
        self.assertTrue(audit_duplicates(REPORT, allow, today=date(2026, 12, 24)))

    def test_ci_command_flags(self):
        self.assertEqual(
            validate_ci_command(
                "cargo tree --workspace --target all -e no-dev --duplicates"
            ),
            [],
        )
        self.assertTrue(validate_ci_command("cargo tree --duplicates"))
        self.assertTrue(
            validate_ci_command(
                "cargo tree --workspace --target all -e normal --duplicates"
            )
        )

    def test_feature_trace_command(self):
        self.assertEqual(feature_trace_command("syn"), "cargo tree -e features -i syn")
        with self.assertRaises(ValueError):
            feature_trace_command("syn; rm -rf /")


if __name__ == "__main__":
    unittest.main()
