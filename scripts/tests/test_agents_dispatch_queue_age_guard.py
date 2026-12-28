import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from agents_dispatch_queue_age_guard import validate_queue


def q(tasks, now=10000, age=3600):
    return validate_queue(tasks, now=now, max_age_s=age)


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(q([{"id": 1, "state": "queued", "queued_at": 9000}]), [])

    def test_aged_unescalated(self):
        e = q([{"id": 1, "state": "queued", "queued_at": 1000}])
        self.assertTrue(any("past age bound" in x for x in e))
        self.assertEqual(
            q([{"id": 1, "state": "queued", "queued_at": 1000, "escalated": True}]), []
        )

    def test_unknown_and_future_queued_at(self):
        self.assertTrue(any("unknown" in x for x in q([{"id": 1, "state": "queued"}])))
        self.assertTrue(
            any(
                "future" in x
                for x in q([{"id": 1, "state": "queued", "queued_at": 20000}])
            )
        )

    def test_claimed_without_heartbeat(self):
        e = q([{"id": 1, "state": "claimed", "queued_at": 9000}])
        self.assertTrue(any("without heartbeat" in x for x in e))

    def test_stale_heartbeat(self):
        e = q(
            [
                {
                    "id": 1,
                    "state": "claimed",
                    "queued_at": 9000,
                    "claim_heartbeat_at": 1000,
                }
            ]
        )
        self.assertTrue(any("heartbeat stale" in x for x in e))

    def test_parked_without_reason(self):
        e = q([{"id": 1, "state": "parked", "queued_at": 9000}])
        self.assertTrue(any("without a reason" in x for x in e))

    def test_duplicate_id_and_terminal_ignored(self):
        e = q(
            [
                {"id": 1, "state": "queued", "queued_at": 9000},
                {"id": 1, "state": "queued", "queued_at": 9000},
            ]
        )
        self.assertTrue(any("duplicate" in x for x in e))
        self.assertEqual(q([{"id": 2, "state": "done"}]), [])

    def test_repeated_dispatch_unescalated(self):
        e = q([{"id": 1, "state": "queued", "queued_at": 9000, "dispatch_count": 5}])
        self.assertTrue(any("dispatched 5x" in x for x in e))


if __name__ == "__main__":
    unittest.main()
