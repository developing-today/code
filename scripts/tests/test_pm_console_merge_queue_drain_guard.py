import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from pm_console_merge_queue_drain_guard import MergeQueue, validate


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([MergeQueue("pm-console")]), [])

    def test_not_draining(self):
        self.assertTrue(validate([MergeQueue("pm-console", merges_in_window=0)]))

    def test_oldest(self):
        self.assertTrue(validate([MergeQueue("pm-console", oldest_age_hours=72)]))

    def test_blocked_no_reason(self):
        self.assertTrue(validate([MergeQueue("pm-console", head_blocked=True)]))

    def test_blocked_with_reason_ok(self):
        self.assertEqual(
            validate(
                [
                    MergeQueue(
                        "pm-console",
                        head_blocked=True,
                        head_block_reason="ff-only pull blocked",
                    )
                ]
            ),
            [],
        )

    def test_skipped_head(self):
        self.assertTrue(
            validate([MergeQueue("pm-console", skipped_head_silently=True)])
        )

    def test_negative(self):
        self.assertTrue(validate([MergeQueue("pm-console", queued=-1)]))

    def test_empty_queue_ok(self):
        self.assertEqual(
            validate(
                [
                    MergeQueue(
                        "pm-console", queued=0, merges_in_window=0, oldest_age_hours=999
                    )
                ]
            ),
            [],
        )


if __name__ == "__main__":
    unittest.main()
