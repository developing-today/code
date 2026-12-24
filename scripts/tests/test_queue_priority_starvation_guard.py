import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from queue_priority_starvation_guard import evaluate

OK = {"queued_tasks": [{"id": "t1", "wait_hours": 2}], "aging_enabled": True}


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(evaluate(OK), [])

    def test_tasks_unknown(self):
        self.assertIn("queued-tasks-unknown", evaluate(dict(OK, queued_tasks=None)))

    def test_starved(self):
        self.assertIn(
            "task-starved",
            evaluate(dict(OK, queued_tasks=[{"id": "t2", "wait_hours": 72}])),
        )

    def test_escalated_not_starved(self):
        self.assertEqual(
            evaluate(
                dict(
                    OK,
                    queued_tasks=[
                        {
                            "id": "t2",
                            "wait_hours": 72,
                            "escalated": True,
                            "effective_priority_raised": True,
                        }
                    ],
                )
            ),
            [],
        )

    def test_wait_unknown(self):
        self.assertIn(
            "task-wait-unknown", evaluate(dict(OK, queued_tasks=[{"id": "t3"}]))
        )

    def test_escalation_without_raise(self):
        self.assertIn(
            "escalation-without-raise",
            evaluate(
                dict(
                    OK, queued_tasks=[{"id": "t2", "wait_hours": 72, "escalated": True}]
                )
            ),
        )

    def test_aging_disabled_with_starvation(self):
        self.assertIn(
            "aging-disabled-with-starvation",
            evaluate(
                dict(
                    OK,
                    aging_enabled=False,
                    queued_tasks=[{"id": "t2", "wait_hours": 72}],
                )
            ),
        )

    def test_priority_inversion(self):
        self.assertIn(
            "priority-inversion-unnamed",
            evaluate(dict(OK, high_priority_waiting=True, low_priority_running=True)),
        )
        self.assertEqual(
            evaluate(
                dict(
                    OK,
                    high_priority_waiting=True,
                    low_priority_running=True,
                    preemption_noted=True,
                )
            ),
            [],
        )


if __name__ == "__main__":
    unittest.main()
