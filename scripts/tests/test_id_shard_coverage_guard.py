import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from id_shard_coverage_guard import validate_shards


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(validate_shards(["a", "b", "c"], [["a", "b"], ["c"]], 2), [])

    def test_missing_binary(self):
        e = validate_shards(["a", "b", "c"], [["a"], ["b"]], 2)
        self.assertTrue(any("missing" in x for x in e))

    def test_duplicate_across_shards(self):
        e = validate_shards(["a", "b"], [["a", "b"], ["b"]], 2)
        self.assertTrue(any("shards 0 and 1" in x for x in e))

    def test_unknown_binary(self):
        e = validate_shards(["a"], [["a", "zzz"]], 2)
        self.assertTrue(any("unknown" in x for x in e))

    def test_empty_shard(self):
        e = validate_shards(["a"], [["a"], []], 2)
        self.assertTrue(any("empty" in x for x in e))

    def test_over_bound(self):
        e = validate_shards(["a", "b", "c"], [["a", "b", "c"]], 2)
        self.assertTrue(any("over bound" in x for x in e))

    def test_empty_expected(self):
        self.assertTrue(validate_shards([], [["a"]], 2))

    def test_bad_bound_and_dup_expected(self):
        self.assertTrue(
            any("positive" in x for x in validate_shards(["a"], [["a"]], 0))
        )
        self.assertTrue(
            any("duplicates" in x for x in validate_shards(["a", "a"], [["a"]], 2))
        )


if __name__ == "__main__":
    unittest.main()
