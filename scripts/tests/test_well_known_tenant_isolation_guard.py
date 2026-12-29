import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from well_known_tenant_isolation_guard import Route, validate


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(
            validate(
                [
                    Route("r1", "/.well-known/security.txt"),
                    Route("r2", "/.well-known/openid-configuration"),
                    Route("r3", "/tenant/app", owner="tenant", tenant_id="t1"),
                ]
            ),
            [],
        )

    def test_nested_well_known_refused(self):
        self.assertTrue(
            validate([Route("r", "/t1/.well-known/x", owner="tenant", tenant_id="t1")])
        )

    def test_tenant_claim_refused(self):
        self.assertTrue(
            validate([Route("r", "/.well-known/x", owner="tenant", tenant_id="t1")])
        )

    def test_upload_and_override_refused(self):
        self.assertTrue(
            validate([Route("r", "/.well-known/x", tenant_uploadable=True)])
        )
        self.assertTrue(
            validate([Route("r", "/.well-known/x", overrides_origin_metadata=True)])
        )

    def test_unregistered_suffix(self):
        self.assertTrue(
            validate([Route("r", "/.well-known/x", suffix_registered=False)])
        )
        self.assertEqual(
            validate(
                [
                    Route(
                        "r",
                        "/.well-known/x",
                        suffix_registered=False,
                        exception_documented=True,
                    )
                ]
            ),
            [],
        )

    def test_duplicate_suffix_collision(self):
        self.assertTrue(
            validate([Route("a", "/.well-known/x"), Route("b", "/.well-known/x/y")])
        )

    def test_dot_segment_smuggling(self):
        self.assertTrue(
            validate([Route("r", "/tenant/../.well-known/x", owner="tenant")])
        )
        self.assertTrue(
            validate([Route("r", "/tenant/%2e%2e/.well-known/x", owner="tenant")])
        )

    def test_bad_suffix_token(self):
        self.assertTrue(validate([Route("r", "/.well-known/Security.txt")]))
        self.assertTrue(validate([Route("r", "/.well-known/-x")]))


if __name__ == "__main__":
    unittest.main()
