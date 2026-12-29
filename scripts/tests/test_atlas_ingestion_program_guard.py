import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from atlas_ingestion_program_guard import evaluate

OK = {
    "delta_only_updates": True,
    "provenance_extends_3125": True,
    "source_marks_and_lineage": True,
    "secret_outside_secret_dbs": False,
    "classification_revalidated": True,
    "usefulness_filter": True,
    "disk_io_monitored": True,
    "plan_spend_usd": 24.92,
    "plan_ceiling_usd": 24.92,
    "statements_have_dispositions": True,
    "children_linked_to_tracker": True,
    "new_db_not_turso": False,
}


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(evaluate(OK), [])

    def test_delta(self):
        self.assertIn(
            "full-reingest-not-delta", evaluate(dict(OK, delta_only_updates=False))
        )

    def test_provenance(self):
        self.assertIn(
            "provenance-not-extending-3125",
            evaluate(dict(OK, provenance_extends_3125=False)),
        )

    def test_secret(self):
        self.assertIn(
            "secret-material-outside-secret-dbs",
            evaluate(dict(OK, secret_outside_secret_dbs=True)),
        )

    def test_classification(self):
        self.assertIn(
            "classification-not-revalidated",
            evaluate(dict(OK, classification_revalidated=False)),
        )

    def test_spend(self):
        self.assertIn(
            "plan-spend-over-ceiling", evaluate(dict(OK, plan_spend_usd=99.0))
        )

    def test_dispositions(self):
        self.assertIn(
            "statement-dispositions-missing",
            evaluate(dict(OK, statements_have_dispositions=False)),
        )

    def test_children(self):
        self.assertIn(
            "children-not-linked-to-tracker",
            evaluate(dict(OK, children_linked_to_tracker=False)),
        )


if __name__ == "__main__":
    unittest.main()
