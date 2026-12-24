import sys, pathlib, unittest
sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent.parent))
from k8s_pdb_audit import *

def pdb(name, labels, **kw):
    base = {"name": name, "namespace": "prod",
            "selector": {"matchLabels": labels},
            "minAvailable": 1, "workload_kind": "Deployment",
            "unhealthyPodEvictionPolicy": "AlwaysAllow"}
    base.update(kw)
    return base

class T(unittest.TestCase):
    def test_good_pdb(self):
        self.assertEqual(audit_pdbs([pdb("web", {"app": "web"})]), [])

    def test_stateless_default_policy_flagged(self):
        bad = pdb("web", {"app": "web"},
                  unhealthyPodEvictionPolicy=None)
        self.assertTrue(any("AlwaysAllow" in f
                            for f in audit_pdbs([bad])))

    def test_invalid_policy(self):
        bad = pdb("web", {"app": "web"},
                  unhealthyPodEvictionPolicy="Sometimes")
        self.assertTrue(audit_pdbs([bad]))

    def test_overlapping_selectors_same_namespace(self):
        a = pdb("a", {"app": "web"})
        b = pdb("b", {"app": "web", "tier": "fe"})
        self.assertTrue(selectors_overlap(a, b))
        self.assertTrue(any("overlapping" in f
                            for f in audit_pdbs([a, b])))

    def test_disjoint_and_other_namespace_ok(self):
        a = pdb("a", {"app": "web"})
        b = pdb("b", {"app": "api"})
        self.assertFalse(selectors_overlap(a, b))
        c = pdb("c", {"app": "web"}, namespace="staging")
        self.assertEqual(audit_pdbs([a, c]), [])

    def test_expression_overlap(self):
        a = pdb("a", {"app": "web"})
        b = {"name": "b", "namespace": "prod", "minAvailable": 1,
             "selector": {"matchExpressions": [
                 {"key": "app", "operator": "In",
                  "values": ["api", "web"]}]},
             "unhealthyPodEvictionPolicy": "AlwaysAllow",
             "workload_kind": "Deployment"}
        self.assertTrue(selectors_overlap(a, b))
        b["selector"]["matchExpressions"][0]["values"] = ["api"]
        self.assertFalse(selectors_overlap(a, b))

    def test_budget_shape(self):
        both = pdb("a", {"app": "web"}, maxUnavailable=1)
        self.assertTrue(any("mutually exclusive" in f
                            for f in audit_pdbs([both])))
        zero = pdb("a", {"app": "web"}, minAvailable=None,
                   maxUnavailable=0)
        self.assertTrue(any("maxUnavailable 0" in f
                            for f in audit_pdbs([zero])))
        pct = pdb("a", {"app": "web"}, minAvailable="150%")
        self.assertTrue(audit_pdbs([pct]))

    def test_empty_selector_flagged(self):
        empty = pdb("a", {})
        self.assertTrue(any("empty selector" in f
                            for f in audit_pdbs([empty])))

if __name__ == "__main__":
    unittest.main()
