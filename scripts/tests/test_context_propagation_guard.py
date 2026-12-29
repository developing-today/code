import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from context_propagation_guard import evaluate, OK


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(evaluate(OK), [])

    def test_1(self):
        self.assertIn(
            "context-not-inherited",
            evaluate(dict(OK, **{"inherited_downstream": False})),
        )

    def test_2(self):
        self.assertIn(
            "model-must-remember-per-call",
            evaluate(dict(OK, **{"model_must_remember_per_call": True})),
        )

    def test_3(self):
        self.assertIn(
            "chain-restarted-not-extended",
            evaluate(dict(OK, **{"chain_extended_not_restarted": False})),
        )

    def test_4(self):
        self.assertIn(
            "acting-context-indistinguishable",
            evaluate(dict(OK, **{"acting_user_context_distinguished": False})),
        )

    def test_5(self):
        self.assertIn(
            "systemd-origins-indistinguishable",
            evaluate(dict(OK, **{"systemd_origins_distinguished": False})),
        )

    def test_6(self):
        self.assertIn(
            "secret-values-in-context",
            evaluate(dict(OK, **{"secret_values_in_context": True})),
        )

    def test_7(self):
        self.assertIn(
            "absence-not-explicit",
            evaluate(dict(OK, **{"absence_explicit_where_unexposed": False})),
        )


if __name__ == "__main__":
    unittest.main()
