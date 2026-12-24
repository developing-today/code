import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from fleet_sso_guard import audit, PROVIDERS, ROLES


def rec():
    return {
        "external_login": {"providers": list(PROVIDERS), "allowlist": ["drew"]},
        "devtoday_idp": {
            "oidc_provider": True,
            "roles": list(ROLES),
            "sso_button": True,
        },
        "account_linking": {"one_account": True, "proof_both_sides": True},
    }


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(audit(rec()), [])

    def test_missing_provider(self):
        r = rec()
        r["external_login"]["providers"] = ["github"]
        self.assertEqual(len([f for f in audit(r) if "not offered" in f]), 2)

    def test_no_allowlist(self):
        r = rec()
        r["external_login"]["allowlist"] = []
        self.assertTrue(any("allowlist" in f for f in audit(r)))

    def test_open_signup(self):
        r = rec()
        r["external_login"]["allowlist_open_signup"] = True
        self.assertTrue(any("open signup" in f for f in audit(r)))

    def test_no_idp(self):
        r = rec()
        r["devtoday_idp"] = {}
        self.assertTrue(any("OIDC" in f for f in audit(r)))

    def test_unknown_role(self):
        r = rec()
        r["devtoday_idp"]["roles"] = ["superuser"]
        self.assertTrue(any("unknown role" in f for f in audit(r)))

    def test_auto_link_email(self):
        r = rec()
        r["account_linking"]["auto_link_by_email"] = True
        self.assertTrue(any("email" in f for f in audit(r)))

    def test_linking_proof_and_widen(self):
        r = rec()
        r["account_linking"] = {
            "one_account": True,
            "linked_door_widens_allowlist": True,
        }
        f = audit(r)
        self.assertTrue(any("proof" in x for x in f))
        self.assertTrue(any("widen" in x for x in f))


if __name__ == "__main__":
    unittest.main()
