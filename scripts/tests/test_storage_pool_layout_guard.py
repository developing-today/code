import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import copy, unittest
from storage_pool_layout_guard import audit_layout, usable_capacity_tb

GOOD = {
    "hosts": ["a", "b", "c"],
    "pools": [
        {
            "name": "hdd",
            "tier": "hdd",
            "stripes": 3,
            "mirrors": 2,
            "consumers": ["rustfs"],
            "replica_hosts": ["a", "b"],
            "drives": [
                {"host": h, "kind": "hdd", "size_tb": 16}
                for h in ("a", "a", "b", "b", "c", "c")
            ],
        }
    ],
}


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(audit_layout(copy.deepcopy(GOOD)), [])

    def test_usable(self):
        self.assertEqual(usable_capacity_tb(GOOD["pools"][0]), 48.0)

    def test_few_hosts(self):
        g = copy.deepcopy(GOOD)
        g["hosts"] = ["a", "b"]
        self.assertTrue(any("3 hosts" in f for f in audit_layout(g)))

    def test_mirror(self):
        g = copy.deepcopy(GOOD)
        g["pools"][0]["mirrors"] = 1
        g["pools"][0]["stripes"] = 6
        self.assertTrue(any("mirrors < 2" in f for f in audit_layout(g)))

    def test_count_mismatch(self):
        g = copy.deepcopy(GOOD)
        g["pools"][0]["drives"].pop()
        self.assertTrue(any("drives !=" in f for f in audit_layout(g)))

    def test_postgres_on_hdd(self):
        g = copy.deepcopy(GOOD)
        g["pools"][0]["consumers"] = ["postgres"]
        self.assertTrue(any("postgres" in f for f in audit_layout(g)))

    def test_single_replica_host(self):
        g = copy.deepcopy(GOOD)
        g["pools"][0]["replica_hosts"] = ["a", "a"]
        self.assertTrue(any("distinct hosts" in f for f in audit_layout(g)))

    def test_size_divergence(self):
        g = copy.deepcopy(GOOD)
        g["pools"][0]["drives"][0]["size_tb"] = 8
        self.assertTrue(any("diverge" in f for f in audit_layout(g)))


if __name__ == "__main__":
    unittest.main()
