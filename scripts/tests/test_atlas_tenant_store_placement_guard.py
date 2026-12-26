import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from atlas_tenant_store_placement_guard import evaluate

OK = {
    "compared_placements": ["in-d1", "sqlite-file-synced", "turso"],
    "axes_covered": ["consistency", "cost", "latency", "operational_burden"],
    "evidence_backed": True,
    "default_placement": "in-d1",
    "change_conditions_recorded": True,
    "building_sync_tooling": False,
    "existing_sync_tooling_evaluated": True,
    "cross_linked_benchmark_9133": True,
    "cross_linked_parent_9109": True,
    "open_questions_silently_settled": False,
}


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(evaluate(OK), [])

    def test_axes(self):
        self.assertIn(
            "axis-not-covered:latency", evaluate(dict(OK, axes_covered=["cost"]))
        )

    def test_evidence(self):
        self.assertIn(
            "comparison-without-evidence", evaluate(dict(OK, evidence_backed=False))
        )

    def test_default(self):
        self.assertIn(
            "no-chosen-default-placement", evaluate(dict(OK, default_placement=None))
        )

    def test_change(self):
        self.assertIn(
            "change-conditions-not-recorded",
            evaluate(dict(OK, change_conditions_recorded=False)),
        )

    def test_sync(self):
        self.assertIn(
            "building-sync-before-evaluating-existing",
            evaluate(
                dict(
                    OK,
                    building_sync_tooling=True,
                    existing_sync_tooling_evaluated=False,
                )
            ),
        )

    def test_links(self):
        self.assertIn(
            "not-cross-linked-9133",
            evaluate(dict(OK, cross_linked_benchmark_9133=False)),
        )

    def test_settled(self):
        self.assertIn(
            "open-questions-silently-settled",
            evaluate(dict(OK, open_questions_silently_settled=True)),
        )


if __name__ == "__main__":
    unittest.main()
