import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from threat_list_feed import Feed, canonical_subject


class TestFeed(unittest.TestCase):
    def test_canonical(self):
        self.assertEqual(canonical_subject("  Bad   Actor "), "bad actor")

    def test_unsigned_head_refused(self):
        with self.assertRaises(ValueError):
            Feed("pub", 1, [], signed=False)

    def test_unknown_reason_refused(self):
        with self.assertRaises(ValueError):
            Feed("pub", 1, [("x", "vibes")], signed=True)

    def test_duplicate_subject_refused(self):
        with self.assertRaises(ValueError):
            Feed("pub", 1, [("X", "spam"), ("x", "scam")], signed=True)

    def test_delta_gap_refused(self):
        feed = Feed("pub", 2, [], signed=True)
        with self.assertRaises(ValueError):
            feed.apply_delta(1, 3, [], [], True)

    def test_delta_replay_refused(self):
        feed = Feed("pub", 2, [], signed=True)
        with self.assertRaises(ValueError):
            feed.apply_delta(2, 2, [], [], True)

    def test_delta_add_remove_and_immutability(self):
        feed = Feed("pub", 1, [("a", "spam")], signed=True)
        feed2 = feed.apply_delta(1, 2, [("b", "scam")], ["a"], True)
        self.assertEqual(feed2.verdict("a")[0], "allow")
        self.assertEqual(feed2.verdict("b"), ("block", "scam"))
        self.assertEqual(feed.verdict("a")[0], "block")

    def test_local_overrides_win_both_ways(self):
        feed = Feed("pub", 1, [("a", "spam")], signed=True)
        self.assertEqual(feed.verdict("a", {"a": "allow"})[0], "allow")
        self.assertEqual(feed.verdict("z", {"z": "block"})[0], "block")


if __name__ == "__main__":
    unittest.main()
