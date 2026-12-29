import sys, unittest

sys.path.insert(0, "scripts")
from hosted_world_multinode_session_guard import validate, _good


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(validate(_good()), [])

    def test_single_node(self):
        s = _good()
        s["nodes"] = s["nodes"][:1]
        self.assertTrue(any("fewer than two" in f for f in validate(s)))

    def test_two_primaries(self):
        s = _good()
        s["nodes"][1]["role"] = "primary"
        self.assertTrue(any("exactly one primary" in f for f in validate(s)))

    def test_replica_lag(self):
        s = _good()
        s["nodes"][1]["lag_s"] = 99.0
        self.assertTrue(any("over bound" in f for f in validate(s)))
        s["nodes"][1]["lag_s"] = None
        self.assertTrue(any("unmeasured" in f for f in validate(s)))

    def test_migration_identity(self):
        s = _good()
        s["migration"]["world_id_after"] = "w2"
        self.assertTrue(any("changed world identity" in f for f in validate(s)))

    def test_split_brain(self):
        s = _good()
        s["migration"]["source_still_primary"] = True
        self.assertTrue(any("split brain" in f for f in validate(s)))

    def test_principles(self):
        s = _good()
        s["hosted_required"] = True
        s["p2p_behavior_differs"] = True
        s["local_first"] = False
        self.assertEqual(len(validate(s)), 3)

    def test_duplicate_nodes(self):
        s = _good()
        s["nodes"][1]["node_id"] = "laptop"
        self.assertTrue(any("duplicate node" in f for f in validate(s)))
