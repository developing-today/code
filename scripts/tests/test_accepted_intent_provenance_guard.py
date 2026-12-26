import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from accepted_intent_provenance_guard import evaluate, OK


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(evaluate(OK), [])

    def test_1(self):
        self.assertIn(
            "decision-provenance-missing",
            evaluate(dict(OK, **{"decision_provenance_recorded": False})),
        )

    def test_2(self):
        self.assertIn(
            "operation-intent-optional",
            evaluate(dict(OK, **{"operation_intent_required": False})),
        )

    def test_3(self):
        self.assertIn(
            "broker-bypassed", evaluate(dict(OK, **{"through_existing_broker": False}))
        )

    def test_4(self):
        self.assertIn("write-not-atomic", evaluate(dict(OK, **{"write_atomic": False})))

    def test_5(self):
        self.assertIn(
            "replay-not-idempotent", evaluate(dict(OK, **{"replay_idempotent": False}))
        )

    def test_6(self):
        self.assertIn(
            "new-table-before-schema-gate",
            evaluate(dict(OK, **{"schema_gate_respected": False})),
        )

    def test_7(self):
        self.assertIn(
            "unaccepted-intent-written",
            evaluate(dict(OK, **{"intent_without_acceptance": True})),
        )


if __name__ == "__main__":
    unittest.main()
