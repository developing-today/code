import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from mcpx_public_endpoint_guard import check_public_endpoint

OK = {
    k: True
    for k in (
        "discovery",
        "dynamic_registration",
        "authorize_owner_only",
        "google_identity",
        "token_rotation",
        "tokens_hashed_at_rest",
        "root_and_mcp_identical",
        "unauth_401_resource_metadata",
        "bridge_service_token_only",
    )
}
OK["bearer_ref"] = "mcpx.machine-bearer"


class T(unittest.TestCase):
    def test_clean(self):
        self.assertEqual(check_public_endpoint(OK), [])

    def test_missing_discovery(self):
        self.assertIn(
            "missing:discovery", check_public_endpoint(dict(OK, discovery=False))
        )

    def test_bearer_by_value(self):
        self.assertIn(
            "bearer-by-value", check_public_endpoint(dict(OK, bearer_value="v"))
        )

    def test_missing_bearer_ref(self):
        c = dict(OK)
        del c["bearer_ref"]
        self.assertIn("missing:bearer_ref", check_public_endpoint(c))

    def test_bridge_public(self):
        self.assertIn(
            "bridge-public-path",
            check_public_endpoint(dict(OK, bridge_public_path=True)),
        )

    def test_public_signup(self):
        self.assertIn(
            "authorize-public-signup",
            check_public_endpoint(dict(OK, authorize_public_signup=True)),
        )

    def test_no_rotation(self):
        self.assertIn(
            "missing:token_rotation",
            check_public_endpoint(dict(OK, token_rotation=False)),
        )

    def test_no_401_pointer(self):
        self.assertIn(
            "missing:unauth_401_resource_metadata",
            check_public_endpoint(dict(OK, unauth_401_resource_metadata=False)),
        )


if __name__ == "__main__":
    unittest.main()
