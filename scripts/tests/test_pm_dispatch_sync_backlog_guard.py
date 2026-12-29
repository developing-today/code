import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from pm_dispatch_sync_backlog_guard import SyncBacklog, validate


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([SyncBacklog("pm")]), [])

    def test_old_backlog(self):
        self.assertTrue(
            validate([SyncBacklog("pm", backlog_items=3, oldest_age_hours=72)])
        )

    def test_502_streak(self):
        self.assertTrue(validate([SyncBacklog("pm", consecutive_502=3)]))

    def test_recovered_without_task_probe(self):
        self.assertTrue(
            validate([SyncBacklog("pm", reported_recovered=True, task_probe_ok=False)])
        )

    def test_recovered_both_probes_ok(self):
        self.assertEqual(validate([SyncBacklog("pm", reported_recovered=True)]), [])

    def test_not_oldest_first(self):
        self.assertTrue(
            validate(
                [
                    SyncBacklog(
                        "pm",
                        backlog_items=2,
                        oldest_age_hours=1,
                        drain_oldest_first=False,
                    )
                ]
            )
        )

    def test_duplicate_dispatch(self):
        self.assertTrue(validate([SyncBacklog("pm", duplicate_dispatches=1)]))

    def test_empty_with_age(self):
        self.assertTrue(validate([SyncBacklog("pm", oldest_age_hours=5)]))


if __name__ == "__main__":
    unittest.main()
