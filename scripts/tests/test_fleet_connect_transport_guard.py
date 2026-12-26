import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from fleet_connect_transport_guard import evaluate, OK


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(evaluate(OK), [])

    def test_1(self):
        self.assertIn(
            "transport-implicit-by-tool",
            evaluate(dict(OK, **{"transport_chosen_by_tool_invoked": True})),
        )

    def test_2(self):
        self.assertIn(
            "no-session-resume-model",
            evaluate(dict(OK, **{"session_resume_model": False})),
        )

    def test_3(self):
        self.assertIn(
            "drop-semantics-unnamed",
            evaluate(dict(OK, **{"drop_semantics_named": False})),
        )

    def test_4(self):
        self.assertIn(
            "stdin-on-no-stdin-path",
            evaluate(dict(OK, **{"stdin_on_no_stdin_path": True})),
        )

    def test_5(self):
        self.assertIn(
            "interactive-on-exec-path",
            evaluate(dict(OK, **{"interactive_on_exec_path": True})),
        )

    def test_6(self):
        self.assertIn(
            "env-crossing-undeclared",
            evaluate(dict(OK, **{"env_crossing_declared": False})),
        )

    def test_7(self):
        self.assertIn(
            "detached-jobs-die-with-client",
            evaluate(dict(OK, **{"detached_jobs_survive_client_death": False})),
        )


if __name__ == "__main__":
    unittest.main()
