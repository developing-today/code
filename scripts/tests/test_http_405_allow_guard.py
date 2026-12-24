import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from http_405_allow_guard import (audit_source, check_response,
                                  check_status_choice)


class Http405AllowGuardTest(unittest.TestCase):
    def test_exact_allow_no_store_ok(self):
        self.assertEqual(check_response(
            405, ["GET", "HEAD"], ["GET", "HEAD"],
            cache_control="no-store"), [])

    def test_missing_allow_flagged(self):
        findings = check_response(405, None, ["GET"],
                                  cache_control="no-store")
        self.assertTrue(any("no Allow" in f for f in findings))

    def test_empty_allow_only_when_disabled(self):
        self.assertTrue(check_response(
            405, [], ["GET"], cache_control="no-store"))
        self.assertEqual(check_response(
            405, [], [], cache_control="no-store",
            temporarily_disabled=True), [])

    def test_allow_mismatch_flagged(self):
        findings = check_response(
            405, ["GET", "POST"], ["GET"], cache_control="no-store")
        self.assertTrue(any("does not match" in f for f in findings))

    def test_lowercase_and_duplicate_flagged(self):
        findings = check_response(
            405, ["get", "GET"], ["GET"], cache_control="no-store")
        self.assertTrue(any("uppercase" in f for f in findings))
        self.assertTrue(any("duplicate" in f for f in findings))

    def test_dynamic_405_needs_no_store(self):
        findings = check_response(405, ["GET"], ["GET"],
                                  cache_control="max-age=60")
        self.assertTrue(any("no-store" in f for f in findings))

    def test_status_choice_404_501_405(self):
        self.assertEqual(check_status_choice(404, False, True, False), [])
        self.assertEqual(check_status_choice(501, True, False, False), [])
        self.assertEqual(check_status_choice(405, True, True, False), [])
        self.assertTrue(check_status_choice(405, True, False, False))

    def test_source_405_without_allow(self):
        self.assertTrue(audit_source("return Response(status=405)"))
        self.assertEqual(audit_source(
            "return Response(status=405, headers={'Allow': 'GET'})"), [])


if __name__ == "__main__":
    unittest.main()
