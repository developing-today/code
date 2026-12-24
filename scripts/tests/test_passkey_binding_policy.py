import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from passkey_binding_policy import (
    Passkey,
    Registry,
    may_authenticate,
    register,
    revoke_path,
    set_standalone,
)


class T(unittest.TestCase):
    def setUp(self):
        self.reg = Registry()
        register(self.reg, Passkey("c1", "acct", "github"), now=1)

    def test_origin_path_only(self):
        self.assertTrue(
            may_authenticate(self.reg, "c1", account="acct", path="github")[0]
        )
        self.assertFalse(
            may_authenticate(self.reg, "c1", account="acct", path="google")[0]
        )

    def test_standalone_opt_in(self):
        set_standalone(self.reg, "c1", account="acct", standalone=True, now=2)
        self.assertTrue(
            may_authenticate(self.reg, "c1", account="acct", path="google")[0]
        )

    def test_unlimited_keys(self):
        for i in range(10):
            register(self.reg, Passkey(f"k{i}", "acct", "github"), now=i)
        self.assertEqual(len(self.reg.keys), 11)

    def test_credential_one_account(self):
        with self.assertRaises(ValueError):
            register(self.reg, Passkey("c1", "other", "github"), now=2)

    def test_duplicate_refused(self):
        with self.assertRaises(ValueError):
            register(self.reg, Passkey("c1", "acct", "github"), now=2)

    def test_revoked_path_suspends_bound_only(self):
        register(self.reg, Passkey("c2", "acct", "github", standalone=True), now=2)
        revoke_path(self.reg, account="acct", path="github", now=3)
        self.assertFalse(
            may_authenticate(self.reg, "c1", account="acct", path="github")[0]
        )
        self.assertTrue(
            may_authenticate(self.reg, "c2", account="acct", path="github")[0]
        )

    def test_unknown_and_wrong_account(self):
        self.assertFalse(
            may_authenticate(self.reg, "zz", account="acct", path="github")[0]
        )
        self.assertFalse(
            may_authenticate(self.reg, "c1", account="other", path="github")[0]
        )

    def test_audit_recorded(self):
        set_standalone(self.reg, "c1", account="acct", standalone=True, now=5)
        changes = [a["change"] for a in self.reg.audit]
        self.assertEqual(changes, ["register", "standalone"])


if __name__ == "__main__":
    unittest.main()
