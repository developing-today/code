import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from entity_group_boundary_guard import check_group, check_design, MAX_WRITE_QPS

GOOD = {
    "name": "user",
    "entity_count": 500,
    "group_bytes": 1024,
    "write_qps": 50,
    "boundary_keys": ["user_id"],
    "coordinator": {"fallback": "none"},
}


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(check_group(GOOD), [])

    def test_hot_qps(self):
        f = check_group(dict(GOOD, write_qps=MAX_WRITE_QPS + 1))
        self.assertTrue(any("hot-group-write_qps" in x for x in f))

    def test_missing_field(self):
        g = dict(GOOD)
        del g["entity_count"]
        self.assertIn("user:missing-entity_count", check_group(g))

    def test_no_boundary_keys(self):
        f = check_group(dict(GOOD, boundary_keys=[]))
        self.assertIn("user:no-boundary-keys-cannot-split", f)

    def test_fallback_unfenced(self):
        g = dict(GOOD, coordinator={"fallback": "stale-local", "max_stale_ms": 100})
        self.assertIn("user:fallback-without-epoch-fencing", check_group(g))

    def test_fallback_staleness_unbounded(self):
        g = dict(GOOD, coordinator={"fallback": "stale-local", "epoch_fencing": True})
        self.assertTrue(any("staleness-unbounded" in x for x in check_group(g)))

    def test_ryw_on_stale(self):
        g = dict(
            GOOD,
            coordinator={
                "fallback": "stale-local",
                "epoch_fencing": True,
                "max_stale_ms": 100,
                "read_your_writes": "any-replica",
            },
        )
        self.assertIn("user:read-your-writes-on-stale-replica", check_group(g))

    def test_duplicate_group(self):
        self.assertIn("duplicate-group:user", check_design([GOOD, GOOD]))


if __name__ == "__main__":
    unittest.main()
