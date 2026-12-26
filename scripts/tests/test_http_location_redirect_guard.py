import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from http_location_redirect_guard import audit_source, check_response


class HttpLocationRedirectGuardTest(unittest.TestCase):
    def test_relative_201_ok(self):
        self.assertEqual(check_response(201, [("Location", "/items/42")]), [])

    def test_same_origin_redirect_ok(self):
        self.assertEqual(
            check_response(
                302,
                [("Location", "https://app.example/home")],
                request_origin="https://app.example",
            ),
            [],
        )

    def test_missing_location_flagged(self):
        self.assertTrue(check_response(302, []))

    def test_duplicate_location_flagged(self):
        findings = check_response(302, [("Location", "/a"), ("Location", "/b")])
        self.assertTrue(any("exactly one" in f for f in findings))

    def test_scheme_relative_open_redirect(self):
        findings = check_response(302, [("Location", "//evil.example/phish")])
        self.assertTrue(any("scheme-relative" in f for f in findings))
        self.assertTrue(any("allowlist" in f for f in findings))

    def test_cross_origin_allowlisted_ok(self):
        self.assertEqual(
            check_response(
                302,
                [("Location", "https://id.example/login")],
                allowed_origins=("https://id.example",),
            ),
            [],
        )

    def test_fragment_and_dangerous_scheme(self):
        self.assertTrue(
            any(
                "fragment" in f
                for f in check_response(302, [("Location", "/home#token")])
            )
        )
        self.assertTrue(
            any(
                "dangerous" in f
                for f in check_response(302, [("Location", "javascript:alert(1)")])
            )
        )

    def test_source_user_input_redirect(self):
        self.assertTrue(audit_source("redirect(request.args['next'])"))
        self.assertEqual(
            audit_source(
                "if is_safe_url(request.args['next']): redirect(request.args['next'])"
            ),
            [],
        )


if __name__ == "__main__":
    unittest.main()
