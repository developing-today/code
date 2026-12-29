import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from group_commit_batcher import GroupCommitBatcher


class T(unittest.TestCase):
    def test_size_flush(self):
        b = GroupCommitBatcher(1000, 2)
        self.assertIsNone(b.submit("a", 0))
        self.assertEqual(b.submit("b", 1), ["a", "b"])

    def test_window_flush_on_submit(self):
        b = GroupCommitBatcher(100, 64)
        b.submit("a", 0)
        self.assertEqual(b.submit("b", 100), ["a", "b"])

    def test_poll_flush(self):
        b = GroupCommitBatcher(100, 64)
        b.submit("a", 0)
        self.assertIsNone(b.poll(99))
        self.assertEqual(b.poll(100), ["a"])

    def test_poll_empty(self):
        self.assertIsNone(GroupCommitBatcher().poll(10**9))

    def test_commit_ok(self):
        self.assertTrue(GroupCommitBatcher().commit(["a"], True)[0])

    def test_fsync_failure_no_ack(self):
        self.assertFalse(GroupCommitBatcher().commit(["a", "b"], False)[0])

    def test_ceiling_beats_unbatched(self):
        self.assertGreater(GroupCommitBatcher().ceiling_per_sec(), 2000)

    def test_backwards_time(self):
        b = GroupCommitBatcher(100, 64)
        b.submit("a", 10)
        with self.assertRaises(ValueError):
            b.submit("b", 5)


if __name__ == "__main__":
    unittest.main()
