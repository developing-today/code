import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from rust_display_fromstr_audit import audit_source, roundtrip_candidates

GOOD = """
struct UserId(String);
impl Display for UserId {}
impl FromStr for UserId { type Err = ParseUserIdError; }
struct Host<'a>(&'a str);
impl<'a> TryFrom<&'a str> for Host<'a> { type Error = BadHost; }
"""


class DisplayFromStrTests(unittest.TestCase):
    def test_good_source_clean(self):
        self.assertEqual(
            audit_source(GOOD, tests="UserId roundtrip"), [])

    def test_display_without_fromstr(self):
        got = audit_source("struct Slug(String);\n"
                           "impl Display for Slug {}")
        self.assertIn("Slug:display-without-fromstr", got)

    def test_fromstr_without_display(self):
        got = audit_source(
            "struct Slug(String);\n"
            "impl FromStr for Slug { type Err = E; }")
        self.assertIn("Slug:fromstr-without-display", got)

    def test_borrowed_fromstr_should_be_tryfrom(self):
        got = audit_source(
            "struct Host<'a>(&'a str);\n"
            "impl<'a> FromStr for Host<'a> { type Err = E; }")
        self.assertIn("Host:borrowed-wrapper-fromstr", got)

    def test_borrowed_infallible_from_flagged(self):
        got = audit_source(
            "struct Host<'a>(&'a str);\n"
            "impl<'a> From<&'a str> for Host<'a> {}")
        self.assertIn("Host:infallible-from-str-validator", got)
        self.assertNotIn("Host:borrowed-wrapper-no-tryfrom", got)

    def test_borrowed_no_conversion(self):
        got = audit_source("struct Host<'a>(&'a str);")
        self.assertIn("Host:borrowed-wrapper-no-tryfrom", got)

    def test_weak_err_types(self):
        for err in ("()", "String"):
            got = audit_source(
                "struct Slug(String);\nimpl Display for Slug {}\n"
                f"impl FromStr for Slug {{ type Err = {err}; }}")
            self.assertIn(f"Slug:fromstr-err-{err}", got)

    def test_roundtrip_candidates_and_missing_test(self):
        self.assertEqual(roundtrip_candidates(GOOD), ["UserId"])
        got = audit_source(GOOD, tests="fn unrelated() {}")
        self.assertIn("UserId:no-roundtrip-test", got)
        # No test corpus supplied: absence is not a finding.
        self.assertEqual(audit_source(GOOD), [])


if __name__ == "__main__":
    unittest.main()
