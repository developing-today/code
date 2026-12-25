import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import k8s_topology_spread_lint as lint  # noqa: E402


def deployment(constraints, labels=None):
    return {
        "kind": "Deployment",
        "metadata": {"name": "web"},
        "spec": {
            "template": {
                "metadata": {"labels": labels or {"app": "web"}},
                "spec": {"topologySpreadConstraints": constraints},
            }
        },
    }


GOOD = {
    "topologyKey": "topology.kubernetes.io/zone",
    "maxSkew": 1,
    "whenUnsatisfiable": "DoNotSchedule",
    "matchLabelKeys": ["pod-template-hash"],
    "labelSelector": {"matchLabels": {"app": "web"}},
    "nodeTaintsPolicy": "Honor",
}


def codes(findings):
    return {f.code for f in findings}


class TopologySpreadLintTest(unittest.TestCase):
    def test_good_constraint_passes_even_with_tainted_pools(self):
        findings = lint.validate([deployment([dict(GOOD)])], tainted_node_pools=True)
        self.assertEqual(findings, [])

    def test_missing_pod_template_hash(self):
        bad = dict(GOOD)
        del bad["matchLabelKeys"]
        findings = lint.validate([deployment([bad])])
        self.assertIn("missing-pod-template-hash", codes(findings))

    def test_taint_policy_must_be_honor_on_tainted_pools(self):
        for policy in (None, "Ignore"):
            bad = dict(GOOD)
            if policy is None:
                del bad["nodeTaintsPolicy"]
            else:
                bad["nodeTaintsPolicy"] = policy
            findings = lint.validate([deployment([bad])], tainted_node_pools=True)
            self.assertIn("node-taints-policy-not-honor", codes(findings), policy)
            # Without tainted pools the same manifest is fine.
            findings = lint.validate([deployment([bad])])
            self.assertNotIn("node-taints-policy-not-honor", codes(findings), policy)

    def test_min_domains_requires_do_not_schedule(self):
        bad = dict(GOOD, whenUnsatisfiable="ScheduleAnyway", minDomains=3)
        self.assertIn("min-domains-ignored", codes(lint.validate([deployment([bad])])))
        good = dict(GOOD, minDomains=3)
        self.assertEqual(lint.validate([deployment([good])]), [])

    def test_structural_errors(self):
        bad = {
            "maxSkew": 0,
            "whenUnsatisfiable": "Whatever",
            "nodeTaintsPolicy": "Shrug",
            "nodeAffinityPolicy": "Meh",
        }
        found = codes(lint.validate([deployment([bad])]))
        self.assertTrue(
            {
                "missing-topology-key",
                "bad-max-skew",
                "bad-when-unsatisfiable",
                "bad-node-taints-policy",
                "bad-node-affinity-policy",
                "missing-pod-template-hash",
            }
            <= found
        )

    def test_match_label_keys_overlap_and_selector_miss(self):
        bad = dict(GOOD, matchLabelKeys=["pod-template-hash", "app"])
        self.assertIn(
            "match-label-keys-overlap-selector",
            codes(lint.validate([deployment([bad])])),
        )
        bad = dict(GOOD, labelSelector={"matchLabels": {"app": "api"}})
        self.assertIn(
            "selector-misses-template", codes(lint.validate([deployment([bad])]))
        )

    def test_duplicate_constraint_warns_and_non_workloads_skipped(self):
        findings = lint.validate(
            [
                deployment([dict(GOOD), dict(GOOD)]),
                {"kind": "ConfigMap", "metadata": {"name": "x"}},
            ]
        )
        self.assertIn("duplicate-constraint", codes(findings))
        self.assertEqual(lint.errors(findings), [])


if __name__ == "__main__":
    unittest.main()
