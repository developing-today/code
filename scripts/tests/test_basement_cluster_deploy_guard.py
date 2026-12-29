import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from basement_cluster_deploy_guard import audit, may_add_world, capacity

GOOD = {
    "public_endpoints": 1,
    "data_root": "/srv/id",
    "restart_recovery": True,
    "operator_cli": True,
    "backends": [{"name": "iroh", "reach": "private-tunnel"}],
}


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(audit(GOOD), [])

    def test_one_public(self):
        self.assertTrue(audit(dict(GOOD, public_endpoints=0)))

    def test_backend_private(self):
        self.assertTrue(audit(dict(GOOD, backends=[{"name": "db", "reach": "public"}])))

    def test_data_root(self):
        self.assertTrue(audit(dict(GOOD, data_root=None)))

    def test_recovery_and_cli(self):
        self.assertEqual(
            len(audit(dict(GOOD, restart_recovery=False, operator_cli=False))), 2
        )

    def test_add_asleep(self):
        self.assertTrue(may_add_world(world_state="asleep")[0])

    def test_add_awake_refused(self):
        self.assertFalse(may_add_world(world_state="awake")[0])

    def test_capacity(self):
        self.assertTrue(capacity({"awake": 2, "asleep": 50}, awake_ceiling=4)[0])
        self.assertFalse(capacity({"awake": 5}, awake_ceiling=4)[0])


if __name__ == "__main__":
    unittest.main()
