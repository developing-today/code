import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from transport_adapter_contract_guard import evaluate, OK


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(evaluate(OK), [])

    def test_1(self):
        self.assertIn(
            "asymmetric-routing-unsupported",
            evaluate(dict(OK, **{"asymmetric_paths_supported": False})),
        )

    def test_2(self):
        self.assertIn(
            "addressing-undeclared",
            evaluate(dict(OK, **{"addressing_declared": False})),
        )

    def test_3(self):
        self.assertIn(
            "auth-gating-undeclared",
            evaluate(dict(OK, **{"auth_gating_declared": False})),
        )

    def test_4(self):
        self.assertIn(
            "carrier-invents-message-shape",
            evaluate(dict(OK, **{"message_shape_in_contract": False})),
        )

    def test_5(self):
        self.assertIn(
            "sync-claim-without-semantics",
            evaluate(dict(OK, **{"sync_claim_has_bundle_semantics": False})),
        )

    def test_6(self):
        self.assertIn(
            "carrier-bypasses-head-contract",
            evaluate(dict(OK, **{"plugs_into_head_contract": False})),
        )

    def test_7(self):
        self.assertIn(
            "carrier-level-overstated", evaluate(dict(OK, **{"level_overstated": True}))
        )


if __name__ == "__main__":
    unittest.main()
