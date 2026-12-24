import sys, pathlib, unittest
sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent.parent))
from http_conflict_gone_policy import *

GOOD409 = {"kind": "domain_conflict", "status": 409,
           "headers": {"Content-Type": "application/problem+json"},
           "body": {"status": 409, "title": "Conflict",
                    "detail": "version moved", "current_version": 7}}
GOOD410 = {"kind": "permanently_retired", "status": 410,
           "permanently_retired": True,
           "headers": {"Cache-Control": "public, max-age=86400"}}

class T(unittest.TestCase):
    def test_good_409(self):
        self.assertEqual(validate_response(GOOD409), [])

    def test_if_match_is_412_not_409(self):
        self.assertEqual(expected_status("if_match_failed"), 412)
        bad = dict(GOOD409, kind="if_match_failed")
        self.assertTrue(any("412" in f for f in validate_response(bad)))

    def test_409_no_retry_after(self):
        bad = dict(GOOD409, headers={
            "Content-Type": "application/problem+json",
            "Retry-After": "30"})
        self.assertTrue(any("Retry-After" in f
                            for f in validate_response(bad)))

    def test_409_needs_problem_json_and_details(self):
        bad = dict(GOOD409, headers={"Content-Type": "application/json"},
                   body={"status": 409, "title": "x", "detail": "y"})
        findings = validate_response(bad)
        self.assertTrue(any("problem+json" in f for f in findings))
        self.assertTrue(any("conflict details" in f for f in findings))

    def test_good_410(self):
        self.assertEqual(validate_response(GOOD410), [])

    def test_410_restricted_to_retired(self):
        bad = dict(GOOD410, kind="temporarily_removed",
                   permanently_retired=False)
        self.assertTrue(any("permanently retired" in f
                            for f in validate_response(bad)))

    def test_410_needs_explicit_cache_control(self):
        bad = dict(GOOD410, headers={})
        self.assertTrue(any("heuristically cacheable" in f
                            for f in validate_response(bad)))
        auth = dict(GOOD410, authenticated=True)
        self.assertTrue(any("private" in f
                            for f in validate_response(auth)))

    def test_audit_handlers_prefixes_names(self):
        out = audit_handlers([dict(GOOD409, name="update-doc",
                                   headers={})])
        self.assertTrue(out and out[0].startswith("update-doc: "))

if __name__ == "__main__":
    unittest.main()
