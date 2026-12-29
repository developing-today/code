import os, sys, unittest

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
from mcpx_codex_proof_guard import evaluate

GOOD = {
    "relationship_to_253_preserved": True,
    "login_present": True,
    "config_active_on_target": True,
    "call_route": "mcpx",
    "call_succeeded": True,
    "oauth_on_codex_side": True,
    "evidence_distinguishes_route": True,
    "acceptance_claimed": True,
}


def variant(**kw):
    import copy

    r = copy.deepcopy(GOOD)
    r.update(kw)
    return r


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(evaluate(GOOD), [])

    def test_parked_honest(self):
        self.assertEqual(
            evaluate(
                variant(
                    login_present=False,
                    hands_action_recorded=True,
                    acceptance_claimed=False,
                )
            ),
            [],
        )

    def test_parked_claimed(self):
        self.assertTrue(
            any(
                "claimed without" in f
                for f in evaluate(
                    variant(login_present=False, hands_action_recorded=True)
                )
            )
        )

    def test_parked_no_hands(self):
        self.assertTrue(
            any(
                "hands" in f
                for f in evaluate(
                    variant(login_present=False, acceptance_claimed=False)
                )
            )
        )

    def test_direct_bridge(self):
        self.assertTrue(
            any(
                "through mcpx" in f
                for f in evaluate(variant(call_route="direct_bridge"))
            )
        )

    def test_config_and_call(self):
        fs = evaluate(variant(config_active_on_target=False, call_succeeded=False))
        self.assertTrue(any("active" in f for f in fs))
        self.assertTrue(any("successful" in f for f in fs))

    def test_oauth_and_evidence(self):
        fs = evaluate(
            variant(oauth_on_codex_side=False, evidence_distinguishes_route=False)
        )
        self.assertTrue(any("OAuth" in f for f in fs))
        self.assertTrue(any("distinguish" in f for f in fs))

    def test_relationship(self):
        self.assertTrue(
            any(
                "#253" in f
                for f in evaluate(variant(relationship_to_253_preserved=False))
            )
        )


if __name__ == "__main__":
    unittest.main()
