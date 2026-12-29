import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from aes_gcm_siv_policy import (
    nonce_collision_probability,
    max_messages,
    recommend,
    chunk_plan,
    DEFAULT_CHUNK,
)


class T(unittest.TestCase):
    def test_probability_zero_and_monotonic(self):
        self.assertEqual(nonce_collision_probability(1), 0.0)
        self.assertLess(
            nonce_collision_probability(2**20), nonce_collision_probability(2**30)
        )

    def test_max_messages_round_trip(self):
        n = max_messages(2**-32)
        self.assertLessEqual(nonce_collision_probability(n), 2**-31)

    def test_max_messages_rejects_bad_probability(self):
        with self.assertRaises(ValueError):
            max_messages(1.5)

    def test_stateless_random_nonce_migrates(self):
        self.assertEqual(
            recommend("AES-256-GCM", "random", True, False, 100)[0], "migrate"
        )

    def test_multi_writer_migrates(self):
        self.assertEqual(
            recommend("AES-256-GCM", "counter", False, True, 100)[0], "migrate"
        )

    def test_gcm_siv_kept(self):
        self.assertEqual(
            recommend("AES-256-GCM-SIV", "random", True, True, 10**9)[0], "keep"
        )

    def test_counter_single_writer_kept(self):
        self.assertEqual(
            recommend("AES-256-GCM", "counter", False, False, 1000)[0], "keep"
        )

    def test_chunk_plan(self):
        self.assertEqual(chunk_plan(0)["chunks"], 1)
        self.assertEqual(chunk_plan(2 * DEFAULT_CHUNK)["chunks"], 2)
        with self.assertRaises(ValueError):
            chunk_plan(-1)


if __name__ == "__main__":
    unittest.main()
