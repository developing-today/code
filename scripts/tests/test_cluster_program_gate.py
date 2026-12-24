import os, sys, unittest
sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
from cluster_program_gate import DAY_ONE_SERVICES, evaluate, self_check

def codes(p): return {f["code"] for f in evaluate(p)}
def plan(**kw):
    base = {"components": ["talos", "cozystack", "talm"],
            "declarative_config_in_git": True, "hand_built_state": [],
            "node_count": 4, "cloud_monthly_usd": 10,
            "egress_budget_declared": True,
            "day_one_services": sorted(DAY_ONE_SERVICES),
            "build_order": ["hardware-inventory", "talm-bootstrap"]}
    base.update(kw); return base

class T(unittest.TestCase):
    def test_clean_and_self_check(self):
        self.assertEqual(evaluate(plan()), []); self.assertTrue(self_check())
    def test_hashicorp_refused(self):
        self.assertEqual(codes(plan(components=["talos", "Nomad"])),
                         {"cluster-hashicorp-component"})
    def test_declarative_and_hand_built(self):
        p = plan(declarative_config_in_git=False,
                 hand_built_state=["manual vlan"])
        self.assertEqual(codes(p), {"cluster-not-declarative",
                                    "cluster-hand-built-state"})
    def test_node_count_range(self):
        self.assertEqual(codes(plan(node_count=2)),
                         {"cluster-node-count-out-of-range"})
        self.assertEqual(codes(plan(node_count=6)),
                         {"cluster-node-count-out-of-range"})
    def test_cloud_budget(self):
        self.assertEqual(codes(plan(cloud_monthly_usd=75)),
                         {"cluster-cloud-budget-over-ceiling"})
        self.assertEqual(codes(plan(cloud_monthly_usd=None)),
                         {"cluster-cloud-budget-undeclared"})
    def test_egress_budget_required(self):
        self.assertEqual(codes(plan(egress_budget_declared=False)),
                         {"cluster-no-egress-budget"})
    def test_services_and_order(self):
        p = plan(day_one_services=["postgres"],
                 build_order=["talm-bootstrap", "hardware-inventory"])
        self.assertEqual(codes(p), {"cluster-missing-day-one-service",
                                    "cluster-inventory-not-first",
                                    "cluster-bootstrap-before-inventory"})

if __name__ == "__main__":
    unittest.main()
