import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import journal_pure_capture as jp  # noqa: E402


def journal_with(n, every=4):
    journal = jp.CaptureJournal(key=b"k", checkpoint_every=every)
    for i in range(n):
        journal.capture("time.tick", i, state_digest=f"s{i}")
    return journal


class JournalPureCaptureTest(unittest.TestCase):
    def test_capture_chain_verifies(self):
        journal = journal_with(10)
        self.assertEqual(journal.verify_chain(), 10)
        self.assertEqual(journal.entries[0]["prev"], jp.GENESIS)

    def test_uncapturable_kind_refused(self):
        journal = jp.CaptureJournal(key=b"k")
        with self.assertRaises(jp.JournalDivergenceError):
            journal.capture("fs.read", "/etc/passwd")

    def test_tampered_entry_breaks_chain(self):
        journal = journal_with(6)
        journal.entries[3]["value"] = 999
        with self.assertRaises(jp.JournalDivergenceError):
            journal.verify_chain()

    def test_checkpoints_bound_replay(self):
        journal = journal_with(11, every=4)
        self.assertEqual(len(journal.checkpoints), 2)
        self.assertEqual(journal.replay_bound(), 3)
        latest = journal.checkpoints[-1]
        self.assertEqual(journal.verify_chain(from_checkpoint=latest), 3)

    def test_forged_checkpoint_refused(self):
        journal = journal_with(8, every=4)
        forged = dict(journal.checkpoints[-1], head_digest="f" * 64)
        with self.assertRaises(jp.JournalDivergenceError):
            journal.verify_chain(from_checkpoint=forged)

    def test_replay_serves_recorded_values_in_order(self):
        journal = jp.CaptureJournal(key=b"k")
        journal.capture("time.now", 1000)
        journal.capture("random.u64", 42)
        journal.capture("players", ["a"])
        cursor = jp.ReplayCursor(journal)
        self.assertEqual(cursor.next("time.now"), 1000)
        self.assertEqual(cursor.next("random.u64"), 42)
        self.assertEqual(cursor.next("players"), ["a"])
        self.assertTrue(cursor.exhausted)

    def test_replay_divergence_is_named_not_sampled(self):
        journal = jp.CaptureJournal(key=b"k")
        journal.capture("time.now", 1000)
        cursor = jp.ReplayCursor(journal)
        with self.assertRaises(jp.JournalDivergenceError):
            cursor.next("random.u64")  # kind mismatch
        self.assertEqual(cursor.next("time.now"), 1000)
        with self.assertRaises(jp.JournalDivergenceError):
            cursor.next("time.now")  # live effect past journal end


if __name__ == "__main__":
    unittest.main()
