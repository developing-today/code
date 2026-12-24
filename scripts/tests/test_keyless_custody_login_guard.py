import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))

from keyless_custody_login_guard import (
    BINDING_DOMAIN,
    check_binding,
    check_binding_update,
    check_oidc_flow,
    check_opaque_flow,
)


def binding():
    return {
        "domain": BINDING_DOMAIN,
        "id_public_key": "pk",
        "custody_profile": "user-held-blob",
        "recovery_commitment_hash": "h",
        "signature": "sig",
        "account_pointer": {"issuer": "iss", "subject_hash": "sh"},
        "authorizer_holds_id_key": False,
    }


class KeylessCustodyLoginGuardTest(unittest.TestCase):
    def test_good_binding_passes(self):
        self.assertEqual(check_binding(binding()), [])

    def test_authorizer_never_holds_key(self):
        b = binding()
        b["authorizer_holds_id_key"] = True
        self.assertIn("authorizer-holds-id-key", check_binding(b))

    def test_binding_needs_pointer(self):
        b = binding()
        b["account_pointer"] = {}
        self.assertIn("binding-missing-account-pointer", check_binding(b))

    def test_update_authorities(self):
        self.assertEqual(check_binding_update({"authority": "recovery-threshold"}), [])
        self.assertIn(
            "binding-update-authority-insufficient",
            check_binding_update({"authority": "oidc-session"}),
        )

    def test_session_or_reset_never_updates(self):
        findings = check_binding_update(
            {"authority": "id-key-signature", "via_password_reset": True}
        )
        self.assertIn("binding-update-via-session-or-reset", findings)

    def test_oidc_flow_requirements(self):
        flow = {
            "grant": "authorization-code",
            "pkce": True,
            "id_token_claims_checked": ["iss", "aud", "exp", "nonce"],
            "signature_checked": True,
        }
        self.assertEqual(check_oidc_flow(flow), [])
        flow["pkce"] = False
        self.assertIn("oidc-pkce-missing", check_oidc_flow(flow))

    def test_login_alone_authorises_nothing(self):
        flow = {
            "grant": "authorization-code",
            "pkce": True,
            "id_token_claims_checked": ["iss", "aud", "exp", "nonce"],
            "signature_checked": True,
            "login_authorises_id_operation": True,
        }
        self.assertIn("login-alone-authorises-id-operation", check_oidc_flow(flow))

    def test_opaque_server_stores_record_and_ciphertext_only(self):
        flow = {
            "client_side_wrap_from_export_key": True,
            "server_stores": ["registration-record", "ciphertext"],
        }
        self.assertEqual(check_opaque_flow(flow), [])
        flow["server_stores"] = ["registration-record", "id-key"]
        self.assertIn(
            "opaque-server-stores-beyond-record-ciphertext", check_opaque_flow(flow)
        )


if __name__ == "__main__":
    unittest.main()
