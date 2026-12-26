import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from tailnet_opencode_policy_guard import evaluate, ALLOWED_CLASSES, ENDPOINT

G = {
    "grants": [{"dst": ENDPOINT, "src_classes": sorted(ALLOWED_CLASSES)}],
    "codex_env_nodes_can_connect": False,
    "password_auth_enforced": True,
    "sandbox_status": 200,
    "nonauthorized_refused": True,
    "other_consumers_checked": True,
    "aggregator_4870_ok": True,
    "change_and_test_commented": True,
}


class T(unittest.TestCase):
    def test_clean(self):
        self.assertEqual(evaluate(G), [])

    def test_extra_class(self):
        r = {
            **G,
            "grants": [{"dst": ENDPOINT, "src_classes": ["muse-sandbox", "codex-env"]}],
        }
        self.assertTrue(any("extra" in x for x in evaluate(r)))

    def test_no_grant(self):
        self.assertTrue(any("no grant" in x for x in evaluate({**G, "grants": []})))

    def test_codex_can_connect(self):
        self.assertTrue(
            any(
                "codex" in x
                for x in evaluate({**G, "codex_env_nodes_can_connect": True})
            )
        )

    def test_no_password(self):
        self.assertTrue(
            any(
                "password" in x
                for x in evaluate({**G, "password_auth_enforced": False})
            )
        )

    def test_sandbox_broken(self):
        self.assertTrue(
            any("sandbox" in x for x in evaluate({**G, "sandbox_status": 502}))
        )

    def test_aggregator_broken(self):
        self.assertTrue(
            any("4870" in x for x in evaluate({**G, "aggregator_4870_ok": False}))
        )

    def test_uncommented(self):
        self.assertTrue(
            any(
                "commented" in x
                for x in evaluate({**G, "change_and_test_commented": False})
            )
        )


if __name__ == "__main__":
    unittest.main()
