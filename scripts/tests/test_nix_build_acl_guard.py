import sys, unittest
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from nix_build_acl_guard import evaluate

OK = {"nixbld_members": ["nixbld1", "nixbld2"], "store_group": "nixbld",
      "trusted_users": ["root"], "sandbox": True}

class T(unittest.TestCase):
    def test_ok(self): self.assertEqual(evaluate(OK), [])
    def test_group_unknown(self):
        self.assertIn("nixbld-group-unknown",
                      evaluate(dict(OK, nixbld_members=None)))
    def test_group_empty(self):
        self.assertIn("nixbld-group-empty",
                      evaluate(dict(OK, nixbld_members=[])))
    def test_store_world_writable(self):
        self.assertIn("store-world-writable",
                      evaluate(dict(OK, store_world_writable=True)))
    def test_store_group(self):
        self.assertIn("store-group-unexpected",
                      evaluate(dict(OK, store_group="users")))
    def test_socket_world_writable(self):
        self.assertIn("daemon-socket-world-writable",
                      evaluate(dict(OK,
                                    daemon_socket_world_writable=True)))
    def test_trusted_wildcard(self):
        self.assertIn("trusted-users-wildcard",
                      evaluate(dict(OK, trusted_users=["*"])))
    def test_sandbox_off(self):
        self.assertIn("sandbox-off-unexplained",
                      evaluate(dict(OK, sandbox=False)))
        self.assertEqual(evaluate(dict(OK, sandbox=False,
                                       sandbox_off_reason="seat")), [])

if __name__ == "__main__":
    unittest.main()
