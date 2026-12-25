import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from rng_stream_split_guard import check_streams

PARENT = {"seed": 42}


def stream(**kw):
    base = {
        "id": "deal",
        "seed": 1001,
        "derived_from": "splitmix(parent,deal)",
        "counter": 5,
        "last_counter": 5,
    }
    base.update(kw)
    return base


class StreamTests(unittest.TestCase):
    def test_derived_stream_ok(self):
        self.assertEqual(check_streams(PARENT, [stream()]), [])

    def test_duplicate_stream_id(self):
        got = check_streams(PARENT, [stream(), stream(seed=2002)])
        self.assertIn("duplicate-stream-id:deal", got)

    def test_seed_reuse_across_streams(self):
        got = check_streams(PARENT, [stream(), stream(id="shuffle")])
        self.assertIn("seed-reuse:deal:shuffle", got)

    def test_seed_equals_parent(self):
        self.assertIn(
            "stream-seed-equals-parent:deal", check_streams(PARENT, [stream(seed=42)])
        )

    def test_fork_without_derivation(self):
        self.assertIn(
            "fork-without-derivation:deal",
            check_streams(PARENT, [stream(derived_from=None)]),
        )

    def test_derivation_is_copy(self):
        self.assertIn(
            "derivation-is-copy:deal",
            check_streams(PARENT, [stream(derived_from="copy")]),
        )

    def test_counter_regression(self):
        got = check_streams(PARENT, [stream(counter=2, last_counter=9)])
        self.assertIn("counter-regression:deal:9->2", got)

    def test_missing_parent_seed(self):
        self.assertIn("missing-parent-seed", check_streams({}, [stream()]))


if __name__ == "__main__":
    unittest.main()
