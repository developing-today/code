import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from session_capability_panel_guard import evaluate, OK


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(evaluate(OK), [])

    def test_discovery(self):
        self.assertIn(
            "no-adapter-discovery", evaluate(dict(OK, **{"adapter_discovery": False}))
        )

    def test_proof(self):
        self.assertIn(
            "proof-conflated-with-request",
            evaluate(dict(OK, **{"proof_conflated_with_request": True})),
        )

    def test_ops(self):
        self.assertIn(
            "operation-missing:agent-request",
            evaluate(dict(OK, **{"operations": ["status-report"]})),
        )

    def test_receipts(self):
        self.assertIn(
            "no-operation-receipts", evaluate(dict(OK, **{"receipts": False}))
        )

    def test_stale(self):
        self.assertIn(
            "stale-status-as-fresh",
            evaluate(dict(OK, **{"stale_status_as_fresh": True})),
        )

    def test_auth(self):
        self.assertIn(
            "unauthorized-direction-allowed",
            evaluate(dict(OK, **{"unauthorized_direction_allowed": True})),
        )

    def test_unknown(self):
        self.assertIn(
            "unknown-capability-assumed",
            evaluate(dict(OK, **{"unknown_capability_assumed": True})),
        )


if __name__ == "__main__":
    unittest.main()
