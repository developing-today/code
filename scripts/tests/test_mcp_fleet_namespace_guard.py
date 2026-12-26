import sys, unittest

sys.path.insert(0, "scripts")
from mcp_fleet_namespace_guard import FleetMcp, validate


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(validate([FleetMcp("x")]), [])

    def test_bad_0_via_mcpx(self):
        self.assertTrue(validate([FleetMcp("x", via_mcpx=False)]))

    def test_bad_1_fourth_copy(self):
        self.assertTrue(validate([FleetMcp("x", fourth_copy=True)]))

    def test_bad_2_namespace(self):
        self.assertTrue(validate([FleetMcp("x", namespace="other")]))

    def test_bad_3_collision(self):
        self.assertTrue(validate([FleetMcp("x", collision=True)]))

    def test_bad_4_forwards_to_mcpx(self):
        self.assertTrue(validate([FleetMcp("x", forwards_to_mcpx=False)]))

    def test_bad_5_remote_auth_managed(self):
        self.assertTrue(validate([FleetMcp("x", remote_auth_managed=False)]))

    def test_bad_6_fanout_modes(self):
        self.assertTrue(validate([FleetMcp("x", fanout_modes=("map",))]))


if __name__ == "__main__":
    unittest.main()
