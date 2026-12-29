import copy
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import cluster_first_workload as m


class FirstWorkloadTest(unittest.TestCase):
    def plan(self):
        return copy.deepcopy(m.demo_plan())

    def test_demo_plan_valid(self):
        self.assertEqual(m.validate_plan(self.plan()), [])

    def test_fluxcd_only(self):
        p = self.plan()
        p["deployer"] = "kubectl-apply"
        self.assertTrue(any("FluxCD" in f for f in m.validate_plan(p)))

    def test_tag_pin_refused(self):
        p = self.plan()
        p["image"] = "registry.example/id-app:latest"
        self.assertTrue(any("digest" in f for f in m.validate_plan(p)))

    def test_unhealthy_dependency(self):
        p = self.plan()
        p["dependencies"]["postgres"] = "degraded"
        self.assertTrue(any("postgres" in f for f in m.validate_plan(p)))

    def test_plaintext_secrets_refused(self):
        p = self.plan()
        p["secrets"]["plaintext_in_git"] = True
        self.assertTrue(any("plaintext" in f for f in m.validate_plan(p)))

    def test_scratch_proof_order(self):
        p = self.plan()
        p["scratch_redeploy"] = ["sync", "verify"]
        self.assertTrue(any("scratch" in f for f in m.validate_plan(p)))

    def test_hand_built_state_banned(self):
        p = self.plan()
        p["hand_built_state"] = True
        self.assertTrue(any("hand-built" in f for f in m.validate_plan(p)))


if __name__ == "__main__":
    unittest.main()
