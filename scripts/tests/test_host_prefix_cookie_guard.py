import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from host_prefix_cookie_guard import validate, _good


class HostPrefixCookieGuardTest(unittest.TestCase):
    def test_good_record_passes(self):
        self.assertEqual(validate(_good()), [])

    def test_missing_prefix_flagged(self):
        self.assertTrue(validate(dict(_good(), name="session")))

    def test_non_root_path_flagged(self):
        self.assertTrue(validate(dict(_good(), path="/app")))

    def test_missing_secure_flagged(self):
        self.assertTrue(validate(dict(_good(), secure=False)))

    def test_domain_attribute_flagged(self):
        self.assertTrue(validate(dict(_good(), domain="example.com")))

    def test_session_without_httponly_flagged(self):
        self.assertTrue(validate(dict(_good(), httponly=False)))

    def test_unbounded_lifetime_flagged(self):
        self.assertTrue(validate(dict(_good(), max_age_seconds=None)))

    def test_absolute_expires_flagged(self):
        self.assertTrue(validate(dict(_good(), expires_present=True)))


if __name__ == "__main__":
    unittest.main()
