import copy, sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from k8s_networkpolicy_default_deny import validate_namespace, seed_policies

LABELS = {"network-policy": "default-deny"}


class T(unittest.TestCase):
    def test_seed_is_compliant(self):
        self.assertEqual(
            validate_namespace("workloads", LABELS, seed_policies("workloads")), []
        )

    def test_unlabelled_namespace_skipped(self):
        self.assertEqual(validate_namespace("other", {}, []), [])

    def test_missing_policies_flagged(self):
        errs = validate_namespace("workloads", LABELS, [])
        self.assertTrue(any("default-deny" in e for e in errs))
        self.assertTrue(any("CoreDNS" in e for e in errs))

    def test_selector_split_flagged(self):
        pols = seed_policies("workloads")
        pols[1]["spec"]["egress"][0]["to"] = [
            {
                "namespaceSelector": {
                    "matchLabels": {"kubernetes.io/metadata.name": "kube-system"}
                }
            },
            {"podSelector": {"matchLabels": {"k8s-app": "kube-dns"}}},
        ]
        errs = validate_namespace("workloads", LABELS, pols)
        self.assertTrue(any("selector split" in e for e in errs))

    def test_dns_tcp_missing_flagged(self):
        pols = seed_policies("workloads")
        pols[1]["spec"]["egress"][0]["ports"] = [{"protocol": "UDP", "port": 53}]
        self.assertTrue(validate_namespace("workloads", LABELS, pols))

    def test_dns_extra_port_flagged(self):
        pols = seed_policies("workloads")
        pols[1]["spec"]["egress"][0]["ports"].append({"protocol": "TCP", "port": 443})
        self.assertTrue(
            any("exactly" in e for e in validate_namespace("workloads", LABELS, pols))
        )

    def test_default_deny_with_rules_not_counted(self):
        pols = seed_policies("workloads")
        pols[0]["spec"]["ingress"] = [{"from": []}]
        self.assertTrue(
            any(
                "missing default-deny" in e
                for e in validate_namespace("workloads", LABELS, pols)
            )
        )

    def test_seed_namespaces(self):
        for p in seed_policies("ns1"):
            self.assertEqual(p["metadata"]["namespace"], "ns1")


if __name__ == "__main__":
    unittest.main()
