import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from id_shard_cache_key_guard import validate_cache_keys


def entry(**kw):
    d = {
        "shard": "id-0",
        "cache_key": "id-abc123-rust1.99",
        "lockfile_hash": "abc123",
        "toolchain": "rust1.99",
        "restore_kind": "exact",
        "head_sha": "h1",
        "restored_head_sha": "h1",
    }
    d.update(kw)
    return d


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(validate_cache_keys([entry()]), [])

    def test_key_missing_lockfile(self):
        self.assertTrue(
            any(
                "lockfile" in x
                for x in validate_cache_keys([entry(cache_key="id-rust1.99")])
            )
        )

    def test_key_missing_toolchain(self):
        self.assertTrue(
            any(
                "toolchain" in x
                for x in validate_cache_keys([entry(cache_key="id-abc123")])
            )
        )

    def test_stale_exact(self):
        self.assertTrue(
            any(
                "stale" in x
                for x in validate_cache_keys([entry(restored_head_sha="h0")])
            )
        )

    def test_partial_named_ok(self):
        self.assertEqual(
            validate_cache_keys(
                [entry(restore_kind="partial", restored_head_sha="h0")]
            ),
            [],
        )

    def test_partial_without_source(self):
        self.assertTrue(
            any(
                "partial" in x
                for x in validate_cache_keys(
                    [entry(restore_kind="partial", restored_head_sha="")]
                )
            )
        )

    def test_miss_counted_hit(self):
        self.assertTrue(
            any(
                "miss counted" in x
                for x in validate_cache_keys(
                    [entry(restore_kind="miss", counted_as_hit=True)]
                )
            )
        )

    def test_empty(self):
        self.assertTrue(any("no shard" in x for x in validate_cache_keys([])))


if __name__ == "__main__":
    unittest.main()
