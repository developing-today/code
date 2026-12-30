import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from cluster_cozystack_readiness import (  # noqa: E402
    example_plan,
    validate_cozystack_plan,
)


class ClusterCozystackReadinessTest(unittest.TestCase):
    def setUp(self):
        self.plan = example_plan()

    def test_complete_install_plan_validates(self):
        self.assertEqual(validate_cozystack_plan(self.plan), (True, []))

    def test_prerequisites_block_install(self):
        self.plan["talos_bootstrap_complete"] = False
        self.plan["interconnect_complete"] = False
        ok, findings = validate_cozystack_plan(self.plan)
        self.assertFalse(ok)
        self.assertEqual(len([f for f in findings if "prerequisite" in f]), 2)

    def test_latest_or_range_pin_refused(self):
        for pin in ("latest", ">=1.6", "1.6"):
            self.plan["version_pin"] = pin
            self.assertFalse(validate_cozystack_plan(self.plan)[0], pin)

    def test_unhealthy_or_duplicate_nodes_refused(self):
        self.plan["nodes"][1]["healthy"] = False
        self.plan["nodes"][2]["name"] = "node-1"
        ok, findings = validate_cozystack_plan(self.plan)
        self.assertFalse(ok)
        self.assertTrue(any("health is not verified" in f for f in findings))
        self.assertTrue(any("unique" in f for f in findings))

    def test_health_checks_need_evidence(self):
        self.plan["health_checks"]["storage"]["evidence"] = ""
        ok, findings = validate_cozystack_plan(self.plan)
        self.assertFalse(ok)
        self.assertTrue(any("storage" in f for f in findings))

    def test_public_dashboard_refused(self):
        self.plan["access"]["public_dashboard"] = True
        ok, findings = validate_cozystack_plan(self.plan)
        self.assertFalse(ok)
        self.assertTrue(any("must not be public" in f for f in findings))

    def test_upgrade_must_be_newer_within_skew(self):
        self.assertTrue(validate_cozystack_plan(self.plan, "upgrade")[0])
        self.plan["version_pin"] = "1.9.0"
        ok, findings = validate_cozystack_plan(self.plan, "upgrade")
        self.assertFalse(ok)
        self.assertTrue(any("skew" in f for f in findings))
        self.plan["version_pin"] = "1.6.2"
        self.assertFalse(validate_cozystack_plan(self.plan, "upgrade")[0])


if __name__ == "__main__":
    unittest.main()
