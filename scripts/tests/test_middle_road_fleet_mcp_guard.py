import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from middle_road_fleet_mcp_guard import evaluate, OK


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(evaluate(OK), [])

    def test_1(self):
        self.assertIn(
            "convergence-rule-broken",
            evaluate(dict(OK, **{"convergence_through_mcpx": False})),
        )

    def test_2(self):
        self.assertIn(
            "mcpx-replication",
            evaluate(dict(OK, **{"replicates_mcpx_dynamic_providers": True})),
        )

    def test_3(self):
        self.assertIn(
            "stale-surface-no-refresh",
            evaluate(dict(OK, **{"surface_refresh_on_change": False})),
        )

    def test_4(self):
        self.assertIn(
            "no-code-mode-fallback",
            evaluate(dict(OK, **{"code_mode_fallback_available": False})),
        )

    def test_5(self):
        self.assertIn(
            "no-dynamic-attach",
            evaluate(dict(OK, **{"dynamic_attach_by_id_or_uri": False})),
        )

    def test_6(self):
        self.assertIn(
            "attach-removal-undeclared",
            evaluate(dict(OK, **{"attach_entries_removable_or_pinned": False})),
        )

    def test_7(self):
        self.assertIn(
            "graph-exposure-auth-undeclared",
            evaluate(dict(OK, **{"graph_exposure_auth_declared": False})),
        )


if __name__ == "__main__":
    unittest.main()
