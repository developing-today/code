import copy
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import cluster_platform_services as m


class PlatformServicesTest(unittest.TestCase):
    def plan(self):
        return copy.deepcopy(m.demo_plan())

    def test_demo_plan_valid(self):
        self.assertEqual(m.validate_plan(self.plan()), [])

    def test_missing_service(self):
        p = self.plan()
        p["services"] = p["services"][:3]
        self.assertTrue(any("fluxcd" in f for f in m.validate_plan(p)))

    def test_hashicorp_banned(self):
        p = self.plan()
        p["services"][0]["image"] = "hashicorp/vault:1"
        self.assertTrue(any("banned" in f for f in m.validate_plan(p)))

    def test_health_check_required(self):
        p = self.plan()
        p["services"][1]["health_check"] = False
        self.assertTrue(any("health check" in f for f in m.validate_plan(p)))

    def test_storage_decision_needs_evidence(self):
        p = self.plan()
        p["object_storage"]["evidence"] = []
        self.assertTrue(any("evidence" in f for f in m.validate_plan(p)))

    def test_witness_and_node_loss(self):
        p = self.plan()
        p["replication"] = {"node_loss_tested": False}
        findings = m.validate_plan(p)
        self.assertTrue(any("witness" in f for f in findings))
        self.assertTrue(any("node-loss" in f for f in findings))

    def test_tunnels_required(self):
        p = self.plan()
        p["tunnels"] = ["tailscale"]
        self.assertTrue(any("cloudflare" in f for f in m.validate_plan(p)))


if __name__ == "__main__":
    unittest.main()
