import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from pm_workers_edition_guard import evaluate

OK = {
    "worker_count": 1,
    "language": "typescript",
    "durable_object_roles": ["reconcile-writer", "live-board-state"],
    "data_model": "laptop-stack-9060",
    "silent_divergences": [],
    "writers_of_record": 1,
    "v1_parity_list": ["board-views", "needs-attention"],
    "deferred_surfaces": ["quota-views"],
    "ingest_path": "scheduled-worker",
}


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(evaluate(OK), [])

    def test_not_one_worker(self):
        self.assertIn("not-one-worker", evaluate(dict(OK, worker_count=3)))

    def test_not_typescript(self):
        self.assertIn("not-typescript", evaluate(dict(OK, language="rust")))

    def test_do_roles(self):
        self.assertIn(
            "durable-object-role-unjustified",
            evaluate(dict(OK, durable_object_roles=["reconcile-writer", "cache"])),
        )
        self.assertIn(
            "reconcile-writer-not-durable-object",
            evaluate(dict(OK, durable_object_roles=["presence"])),
        )

    def test_data_model(self):
        self.assertIn("data-model-diverged", evaluate(dict(OK, data_model="new-model")))
        self.assertIn(
            "silent-model-divergence", evaluate(dict(OK, silent_divergences=["edges"]))
        )

    def test_writer_of_record(self):
        self.assertIn(
            "writer-of-record-not-single", evaluate(dict(OK, writers_of_record=2))
        )
        self.assertIn(
            "writer-of-record-not-single", evaluate(dict(OK, writers_of_record=0))
        )

    def test_parity_and_deferrals(self):
        self.assertIn("v1-parity-list-missing", evaluate(dict(OK, v1_parity_list=[])))
        self.assertIn(
            "deferrals-not-explicit", evaluate(dict(OK, deferred_surfaces=None))
        )

    def test_ingest(self):
        self.assertIn("ingest-path-undeclared", evaluate(dict(OK, ingest_path=None)))


if __name__ == "__main__":
    unittest.main()
