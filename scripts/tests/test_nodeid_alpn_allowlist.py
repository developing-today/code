import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from nodeid_alpn_allowlist import AllowlistError, authorize, build_allowlist

ALLOW = build_allowlist(
    [
        {"node_id": "n1", "alpns": ["fleet/1", "fleet-kv/1"]},
        {"node_id": "n2", "alpns": ["fleet/1"], "revoked": True},
    ]
)


class T(unittest.TestCase):
    def test_enrolled_allowed(self):
        v = authorize(ALLOW, "n1", "fleet/1", authenticated=True)
        self.assertTrue(v["allowed"])

    def test_unknown_refused_despite_authentication(self):
        v = authorize(ALLOW, "n9", "fleet/1", authenticated=True)
        self.assertFalse(v["allowed"])
        self.assertEqual(v["reason"], "unknown_node")

    def test_revoked_refused(self):
        v = authorize(ALLOW, "n2", "fleet/1", authenticated=True)
        self.assertEqual(v["reason"], "revoked")

    def test_alpn_scoped(self):
        v = authorize(ALLOW, "n1", "other/1", authenticated=True)
        self.assertEqual(v["reason"], "alpn_not_allowed")
        self.assertTrue(
            authorize(ALLOW, "n1", "fleet-kv/1", authenticated=True)["allowed"]
        )

    def test_unauthenticated_refused(self):
        v = authorize(ALLOW, "n1", "fleet/1", authenticated=False)
        self.assertEqual(v["reason"], "unauthenticated")

    def test_refusal_log_names_node_and_alpn(self):
        v = authorize(ALLOW, "n9", "fleet/1", authenticated=True)
        self.assertEqual(v["log"]["node_id"], "n9")
        self.assertEqual(v["log"]["alpn"], "fleet/1")
        self.assertEqual(v["log"]["event"], "accept_refused")

    def test_duplicate_enrollment_refused(self):
        with self.assertRaises(AllowlistError):
            build_allowlist(
                [{"node_id": "n1", "alpns": ["a"]}, {"node_id": "n1", "alpns": ["b"]}]
            )


if __name__ == "__main__":
    unittest.main()
