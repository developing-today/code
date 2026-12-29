import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from pm_management_surface_guard import evaluate

OK = {
    "components_covered": [
        "aggregator",
        "fleet-feed",
        "dashboard",
        "orchestration",
        "dispatch",
        "usage-hub",
    ],
    "actions": ["inspect", "pause", "repair"],
    "single_surface": True,
    "schema_map_matches_live": True,
    "single_writer_respected": True,
    "repair_actions_documented": True,
    "started": True,
    "phases_1_to_4_closed": True,
    "p0_backup_legs_verified": True,
    "p1_schema_vetted": True,
    "pause_bypasses_writer": False,
}


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(evaluate(OK), [])

    def test_coverage(self):
        self.assertIn(
            "component-coverage-incomplete",
            evaluate(dict(OK, components_covered=["aggregator"])),
        )

    def test_actions(self):
        self.assertIn("action-set-incomplete", evaluate(dict(OK, actions=["inspect"])))

    def test_surface(self):
        self.assertIn("not-one-surface", evaluate(dict(OK, single_surface=False)))

    def test_drift(self):
        self.assertIn(
            "schema-map-drifted-from-live",
            evaluate(dict(OK, schema_map_matches_live=False)),
        )

    def test_writer(self):
        self.assertIn(
            "single-writer-violated", evaluate(dict(OK, single_writer_respected=False))
        )

    def test_early(self):
        self.assertIn(
            "started-before-phases-1-to-4-closed",
            evaluate(dict(OK, phases_1_to_4_closed=False)),
        )

    def test_pause_bypass(self):
        self.assertIn(
            "pause-bypasses-single-writer",
            evaluate(dict(OK, pause_bypasses_writer=True)),
        )


if __name__ == "__main__":
    unittest.main()
