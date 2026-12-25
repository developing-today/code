import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from id_group_commit_journal_guard import validate, _good


class IdGroupCommitJournalGuardTest(unittest.TestCase):
    def test_good_record_passes(self):
        self.assertEqual(validate(_good()), [])

    def test_no_coalescing_flagged(self):
        self.assertTrue(validate(dict(_good(), waiter_coalescing=False)))

    def test_ack_before_durable_flagged(self):
        self.assertTrue(validate(dict(_good(), ack_before_durable=True)))

    def test_no_fsync_flagged(self):
        self.assertTrue(validate(dict(_good(), fsync_before_ack=False)))

    def test_order_lost_flagged(self):
        self.assertTrue(validate(dict(_good(), order_preserved=False)))

    def test_non_streaming_compaction_flagged(self):
        self.assertTrue(validate(dict(_good(), compaction="load-all")))

    def test_buffer_scales_flagged(self):
        self.assertTrue(validate(dict(_good(), buffer_scales_with_journal=True)))

    def test_unbounded_batch_flagged(self):
        self.assertTrue(validate(dict(_good(), max_batch_entries=None)))


if __name__ == "__main__":
    unittest.main()
