import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from queue_status_label_audit import audit_census, audit_labels, main, reconcile_hint


class T(unittest.TestCase):
    def codes(self, l):
        return [f["code"] for f in audit_labels(l)]

    def test_clean(self):
        self.assertEqual(audit_labels(["queue/queued", "priority/normal"]), [])

    def test_queued_blocked(self):
        self.assertIn(
            "queue-status-contradiction", self.codes(["queue/queued", "status/blocked"])
        )

    def test_multi_queue(self):
        self.assertIn("multi-queue", self.codes(["queue/queued", "queue/parked"]))

    def test_multi_status(self):
        self.assertIn("multi-status", self.codes(["status/blocked", "status/parked"]))

    def test_parked_ready(self):
        self.assertIn(
            "queue-status-contradiction",
            self.codes(["queue/parked", "status/ready-for-agent"]),
        )

    def test_census(self):
        hits = audit_census(
            [
                {"number": 1, "labels": ["queue/queued", "status/parked"]},
                {"number": 2, "labels": []},
            ]
        )
        self.assertEqual(list(hits), [1])
        self.assertTrue(reconcile_hint(hits[1]))

    def test_main(self):
        self.assertEqual(main(), 0)


if __name__ == "__main__":
    unittest.main()
