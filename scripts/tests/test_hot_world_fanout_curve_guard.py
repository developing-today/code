import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from hot_world_fanout_curve_guard import validate_curve, REQUIRED_MEMBERS


def rec(m):
    return {
        "members": m,
        "commit": "abc",
        "host_class": "h",
        "sustained_input": True,
        "p50_ms": 1,
        "p95_ms": 2,
        "p99_ms": 3,
        "batched_append_per_sec": 100,
        "batch_size": 8,
    }


CURVE = [rec(m) for m in REQUIRED_MEMBERS]


class T(unittest.TestCase):
    def test_complete_curve_allows_raise(self):
        self.assertEqual(validate_curve(CURVE, 512), [])

    def test_missing_256_refuses_raise(self):
        self.assertTrue(any("refused" in f for f in validate_curve(CURVE[:2], 512)))

    def test_duplicate_members(self):
        self.assertTrue(validate_curve(CURVE + [rec(64)], 256))

    def test_mixed_commits(self):
        c = [dict(r) for r in CURVE]
        c[0]["commit"] = "other"
        self.assertTrue(validate_curve(c, 256))

    def test_non_monotone_percentiles(self):
        c = [dict(r) for r in CURVE]
        c[1]["p95_ms"] = 0.5
        self.assertTrue(validate_curve(c, 256))

    def test_not_sustained(self):
        c = [dict(r) for r in CURVE]
        c[2]["sustained_input"] = False
        self.assertTrue(validate_curve(c, 256))

    def test_unbatched_append(self):
        c = [dict(r) for r in CURVE]
        c[0]["batch_size"] = 1
        self.assertTrue(validate_curve(c, 256))

    def test_missing_throughput(self):
        c = [dict(r) for r in CURVE]
        del c[0]["batched_append_per_sec"]
        self.assertTrue(validate_curve(c, 256))


if __name__ == "__main__":
    unittest.main()
