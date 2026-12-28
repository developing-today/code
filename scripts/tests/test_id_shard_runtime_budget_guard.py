import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from id_shard_runtime_budget_guard import validate_shards


def shard(name="id-0", dur=600, **kw):
    d = {"shard": name, "duration_seconds": dur}
    d.update(kw)
    return d


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(validate_shards([shard(), shard("id-1", 900)]), [])

    def test_over_budget(self):
        self.assertTrue(
            any("over budget" in x for x in validate_shards([shard(dur=2000)]))
        )

    def test_no_headroom(self):
        self.assertTrue(
            any(
                "headroom" in x
                for x in validate_shards([shard(dur=3000)], budget_seconds=4000)
            )
        )

    def test_missing_duration(self):
        self.assertTrue(
            any("without duration" in x for x in validate_shards([{"shard": "id-0"}]))
        )

    def test_duplicate(self):
        self.assertTrue(
            any("duplicate" in x for x in validate_shards([shard(), shard()]))
        )

    def test_imbalance(self):
        self.assertTrue(
            any(
                "imbalance" in x
                for x in validate_shards([shard(dur=100), shard("id-1", 900)])
            )
        )

    def test_empty(self):
        self.assertTrue(any("no shards" in x for x in validate_shards([])))

    def test_nonpositive(self):
        self.assertTrue(
            any("non-positive" in x for x in validate_shards([shard(dur=0)]))
        )


if __name__ == "__main__":
    unittest.main()
