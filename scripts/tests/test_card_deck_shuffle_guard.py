import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from card_deck_shuffle_guard import check_shuffle

DECK = ["AS", "KS", "QS", "JS"]
OK = ["QS", "AS", "JS", "KS"]


class ShuffleTests(unittest.TestCase):
    def test_seeded_permutation_ok(self):
        self.assertEqual(check_shuffle(DECK, OK, seed=7, replay=list(OK), cut=2), [])

    def test_unseeded_deterministic_named(self):
        self.assertIn("unseeded-shuffle:deterministic-context", check_shuffle(DECK, OK))

    def test_unseeded_nondeterministic_ok(self):
        self.assertEqual(check_shuffle(DECK, OK, deterministic=False), [])

    def test_invalid_seed_named(self):
        self.assertTrue(
            any(f.startswith("invalid-seed") for f in check_shuffle(DECK, OK, seed=-1))
        )

    def test_duplicate_and_missing_named(self):
        got = check_shuffle(DECK, ["AS", "AS", "QS", "JS"], seed=1)
        self.assertIn("duplicate-card:AS:2>1", got)
        self.assertIn("missing-card:KS", got)

    def test_unknown_card_named(self):
        self.assertIn(
            "unknown-card:XX", check_shuffle(DECK, ["XX", "AS", "QS", "JS"], seed=1)
        )

    def test_identity_and_replay_mismatch_named(self):
        self.assertIn(
            "identity-shuffle:not-shuffled", check_shuffle(DECK, DECK, seed=1)
        )
        self.assertIn(
            "shuffle-replay-mismatch:same-seed-diverged",
            check_shuffle(DECK, OK, seed=1, replay=list(reversed(OK))),
        )

    def test_cut_bounds_named(self):
        self.assertIn("cut-no-op:0", check_shuffle(DECK, OK, seed=1, cut=0))
        self.assertIn("cut-out-of-bounds:9", check_shuffle(DECK, OK, seed=1, cut=9))


if __name__ == "__main__":
    unittest.main()
