import unittest
from append_stream_migration_guard import evaluate

S = {
    "name": "e",
    "inserts": 1000,
    "updates": 0,
    "deletes": 0,
    "consumers_audited": True,
    "dual_write": True,
    "ordering_key": "id",
    "partition": "day",
}


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(evaluate({"streams": [S]}), [])

    def test_updates(self):
        self.assertIn(
            "not-append-only-updates:e", evaluate({"streams": [{**S, "updates": 5}]})
        )

    def test_consumers(self):
        self.assertIn(
            "consumers-unaudited:e",
            evaluate({"streams": [{**S, "consumers_audited": False}]}),
        )

    def test_dual(self):
        self.assertIn(
            "dual-write-missing:e", evaluate({"streams": [{**S, "dual_write": False}]})
        )

    def test_order(self):
        self.assertIn(
            "ordering-key-missing:e",
            evaluate({"streams": [{**S, "ordering_key": None}]}),
        )

    def test_jsonb(self):
        self.assertIn(
            "jsonb-without-plan:e",
            evaluate({"streams": [{**S, "payload_jsonb": True}]}),
        )

    def test_deletes(self):
        self.assertIn(
            "deletes-without-tombstone-plan:e",
            evaluate({"streams": [{**S, "deletes": 500}]}),
        )

    def test_rollback(self):
        self.assertIn(
            "cutover-without-rollback", evaluate({"streams": [S], "cutover": True})
        )


if __name__ == "__main__":
    unittest.main()
