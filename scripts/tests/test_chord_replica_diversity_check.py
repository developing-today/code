import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from chord_replica_diversity_check import audit


def good():
    return {
        "replication_factor": 2,
        "nodes": [
            {"id": "a", "host": "h1", "rack": "r1", "az": "z1"},
            {"id": "b", "host": "h2", "rack": "r2", "az": "z2"},
            {"id": "c", "host": "h3", "rack": "r3", "az": "z3"},
        ],
        "successor_lists": {"a": ["b", "c"]},
        "join_policy": {"authenticated": True, "credential_type": "mtls"},
    }


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual([], audit(good()))

    def test_shared_host(self):
        t = good()
        t["nodes"][2]["host"] = "h2"
        self.assertTrue(any("share host" in f for f in audit(t)))

    def test_shared_az(self):
        t = good()
        t["nodes"][2]["az"] = "z2"
        self.assertTrue(any("share az" in f for f in audit(t)))

    def test_vnodes_same_node(self):
        t = good()
        t["successor_lists"] = {"a": [{"id": "b", "vnode": 1}, {"id": "b", "vnode": 2}]}
        self.assertTrue(any("vnodes" in f or "distinct host" in f for f in audit(t)))

    def test_missing_domain_label(self):
        t = good()
        del t["nodes"][1]["rack"]
        self.assertTrue(any("missing rack" in f for f in audit(t)))

    def test_rf_not_met(self):
        t = good()
        t["replication_factor"] = 3
        self.assertTrue(any("replication_factor" in f for f in audit(t)))

    def test_unauthenticated_join(self):
        t = good()
        t["join_policy"] = {"authenticated": False}
        self.assertTrue(any("not authenticated" in f for f in audit(t)))

    def test_self_and_unknown(self):
        t = good()
        t["successor_lists"] = {"a": ["a", "zzz"]}
        f = audit(t)
        self.assertTrue(any("itself" in x for x in f))
        self.assertTrue(any("unknown node" in x for x in f))


if __name__ == "__main__":
    unittest.main()
