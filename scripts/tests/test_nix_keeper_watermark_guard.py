import sys, unittest

sys.path.insert(0, "scripts")
from nix_keeper_watermark_guard import compare, validate_record


def rec(seq=2, digest="a" * 64, ts=1000, version=1):
    return {"version": version, "seq": seq, "digest": digest, "ts": ts}


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(compare(rec(seq=1), rec(), now=1100), [])

    def test_first(self):
        self.assertEqual(compare(None, rec(), now=1100), [])

    def test_seq_regression(self):
        self.assertTrue(
            any(
                "seq-regression" in f for f in compare(rec(seq=5), rec(seq=4), now=1100)
            )
        )

    def test_same_seq_diff_digest(self):
        self.assertTrue(
            any("same-seq" in f for f in compare(rec(), rec(digest="b" * 64), now=1100))
        )

    def test_ts_regression(self):
        self.assertTrue(
            any(
                "ts-regression" in f
                for f in compare(rec(ts=1000), rec(seq=3, ts=900), now=1100)
            )
        )

    def test_future(self):
        self.assertTrue(
            any("future" in f for f in compare(None, rec(ts=99999), now=1100))
        )

    def test_bad_digest_version(self):
        f = validate_record(rec(digest="xyz", version=9))
        self.assertTrue(any("bad-digest" in x for x in f))
        self.assertTrue(any("unknown-version" in x for x in f))

    def test_oversized(self):
        self.assertTrue(
            any("oversized" in f for f in validate_record(rec(), size_bytes=99999))
        )


if __name__ == "__main__":
    unittest.main()
