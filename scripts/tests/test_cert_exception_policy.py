import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from cert_exception_policy import ExceptionPolicy


class T(unittest.TestCase):
    def setUp(self):
        self.p = ExceptionPolicy()
        assert self.p.grant("e1", "prov", "cap", "why", "a", "b", 0, 100)[0]

    def test_certified_admits(self):
        self.assertTrue(self.p.admit("x", "y", True, 0)[0])

    def test_exception_admits_and_audits(self):
        self.assertTrue(self.p.admit("prov", "cap", False, 50)[0])
        self.assertEqual(len(self.p.audit), 1)

    def test_expired_admits_nothing(self):
        self.assertFalse(self.p.admit("prov", "cap", False, 100)[0])

    def test_wrong_capability(self):
        self.assertFalse(self.p.admit("prov", "other", False, 50)[0])

    def test_wildcard_refused(self):
        self.assertFalse(self.p.grant("e2", "*", "cap", "w", "a", "b", 0, 10)[0])

    def test_self_approval_refused(self):
        self.assertFalse(self.p.grant("e2", "p", "c", "w", "a", "a", 0, 10)[0])

    def test_overlong_refused(self):
        self.assertFalse(self.p.grant("e2", "p", "c", "w", "a", "b", 0, 10**9)[0])

    def test_revoke_and_expiring(self):
        self.assertEqual(self.p.expiring(90, 20), ["e1"])
        self.assertTrue(self.p.revoke("e1", 91)[0])
        self.assertFalse(self.p.admit("prov", "cap", False, 92)[0])


if __name__ == "__main__":
    unittest.main()
