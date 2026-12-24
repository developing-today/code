import os
import sys
import unittest

sys.path.insert(
    0, os.path.join(os.path.dirname(__file__), "..")
)

import k8s_affinity_lint as lint


def node_pod(expressions, fields=None):
    term = {"matchExpressions": expressions}
    if fields:
        term["matchFields"] = fields
    return {
        "spec": {
            "affinity": {
                "nodeAffinity": {
                    "requiredDuringSchedulingIgnoredDuringExecution": {
                        "nodeSelectorTerms": [term]
                    }
                }
            }
        }
    }


def anti_pod(term):
    return {
        "spec": {
            "affinity": {
                "podAntiAffinity": {
                    "requiredDuringSchedulingIgnoredDuringExecution": [
                        term
                    ]
                }
            }
        }
    }


class AffinityLintTest(unittest.TestCase):
    def test_valid_node_and_pod_affinity_pass(self):
        p = node_pod(
            [
                {
                    "key": "topology.kubernetes.io/zone",
                    "operator": "In",
                    "values": ["a"],
                },
                {"key": "gpu", "operator": "Exists"},
                {"key": "cores", "operator": "Gt", "values": ["4"]},
            ]
        )
        self.assertEqual(lint.audit_affinity(p), [])
        p = anti_pod(
            {
                "topologyKey": "kubernetes.io/hostname",
                "labelSelector": {"matchLabels": {"app": "web"}},
                "matchLabelKeys": ["version"],
            }
        )
        self.assertEqual(lint.audit_affinity(p), [])

    def test_in_without_values_and_exists_with_values(self):
        findings = lint.audit_affinity(
            node_pod([{"key": "zone", "operator": "In"}])
        )
        self.assertTrue(any("values" in f for f in findings))
        findings = lint.audit_affinity(
            node_pod(
                [{"key": "gpu", "operator": "Exists", "values": ["x"]}]
            )
        )
        self.assertTrue(any("must not carry" in f for f in findings))

    def test_gt_lt_need_one_integer(self):
        for values in ([], ["1", "2"], ["many"]):
            findings = lint.audit_affinity(
                node_pod(
                    [{"key": "cores", "operator": "Lt", "values": values}]
                )
            )
            self.assertTrue(findings, values)

    def test_unknown_operator_and_field_operator_set(self):
        findings = lint.audit_affinity(
            node_pod([{"key": "zone", "operator": "Near", "values": ["a"]}])
        )
        self.assertTrue(any("operator" in f for f in findings))
        findings = lint.audit_affinity(
            node_pod(
                [],
                fields=[{"key": "metadata.name", "operator": "Exists"}],
            )
        )
        self.assertTrue(any("operator" in f for f in findings))

    def test_topology_key_required_and_qualified(self):
        findings = lint.audit_affinity(anti_pod({"labelSelector": {}}))
        self.assertTrue(any("topologyKey is required" in f for f in findings))
        findings = lint.audit_affinity(
            anti_pod({"topologyKey": "rack", "labelSelector": {}})
        )
        self.assertTrue(any("qualified" in f for f in findings))

    def test_match_and_mismatch_keys_disjoint(self):
        findings = lint.audit_affinity(
            anti_pod(
                {
                    "topologyKey": "kubernetes.io/hostname",
                    "matchLabelKeys": ["version"],
                    "mismatchLabelKeys": ["version"],
                }
            )
        )
        self.assertTrue(any("both" in f for f in findings))

    def test_match_label_key_not_pinned_in_selector(self):
        findings = lint.audit_affinity(
            anti_pod(
                {
                    "topologyKey": "kubernetes.io/hostname",
                    "labelSelector": {
                        "matchLabels": {"version": "v2"}
                    },
                    "matchLabelKeys": ["version", "version"],
                }
            )
        )
        self.assertTrue(any("pinned" in f for f in findings))
        self.assertTrue(any("repeats" in f for f in findings))

    def test_preferred_weight_range(self):
        p = {
            "spec": {
                "affinity": {
                    "podAntiAffinity": {
                        "preferredDuringSchedulingIgnoredDuringExecution": [
                            {
                                "weight": 101,
                                "podAffinityTerm": {
                                    "topologyKey": "kubernetes.io/hostname"
                                },
                            }
                        ]
                    }
                }
            }
        }
        findings = lint.audit_affinity(p)
        self.assertTrue(any("weight" in f for f in findings))


if __name__ == "__main__":
    unittest.main()
