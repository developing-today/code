import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from gopls_worktree_proof_guard import evaluate

G = {
    "daemon_config_generation": "g1",
    "mcpx_scope": "worktree",
    "proof_route": "mcpx-daemon",
    "main_checkout": {"go_package_api_ok": True, "session": "s1"},
    "linked_worktree": {
        "go_package_api_ok": True,
        "root": "/wt",
        "expected_root": "/wt",
        "session": "s2",
    },
    "instances": [
        {"checkout": "/m", "instance_id": "a", "scope": "worktree"},
        {"checkout": "/wt", "instance_id": "b", "scope": "worktree"},
    ],
}
import copy


class T(unittest.TestCase):
    def v(self, **kw):
        r = copy.deepcopy(G)
        r.update(kw)
        return evaluate(r)

    def test_clean(self):
        self.assertEqual(evaluate(G), [])

    def test_no_generation(self):
        self.assertTrue(
            any("generation" in x for x in self.v(daemon_config_generation=""))
        )

    def test_wrong_scope(self):
        self.assertTrue(any("scope" in x for x in self.v(mcpx_scope="global")))

    def test_direct_bridge(self):
        self.assertTrue(
            any("direct bridge" in x for x in self.v(proof_route="direct-bridge"))
        )

    def test_ci_runner(self):
        self.assertTrue(any("CI runner" in x for x in self.v(proof_route="ci-runner")))

    def test_main_api_fail(self):
        self.assertTrue(
            any(
                "main checkout" in x
                for x in self.v(
                    main_checkout={"go_package_api_ok": False, "session": "s"}
                )
            )
        )

    def test_wrong_root(self):
        r = copy.deepcopy(G)
        r["linked_worktree"]["root"] = "/other"
        self.assertTrue(any("rooted" in x for x in evaluate(r)))

    def test_same_instance(self):
        r = copy.deepcopy(G)
        r["instances"][1]["instance_id"] = "a"
        self.assertTrue(any("distinct gopls" in x for x in evaluate(r)))


if __name__ == "__main__":
    unittest.main()
