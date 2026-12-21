import unittest
from pathlib import Path

from check import validate_document, validate_manifest_set


DNS_RULE_TEMPLATE = """\
apiVersion: networking.k8s.io/v1
kind: NetworkPolicy
metadata:
  name: allow-coredns-egress
  namespace: workloads
spec:
  podSelector: {{}}
  policyTypes: [Egress]
  egress:
    - to:
{peers}
      ports:
        - protocol: UDP
          port: 53
        - protocol: TCP
          port: 53
"""


class NetworkPolicyDnsScopeTests(unittest.TestCase):
    def test_workloads_manifest_has_default_deny_and_scoped_dns(self):
        path = Path(__file__).with_name("manifests") / "workloads.yaml"
        self.assertEqual(validate_manifest_set([(str(path), path.read_text())]), [])

    def test_labeled_workload_namespace_requires_both_baseline_policies(self):
        namespace = """\
apiVersion: v1
kind: Namespace
metadata:
  name: workloads
  labels:
    network-policy: default-deny
"""

        errors = validate_manifest_set([("namespace.yaml", namespace)])
        self.assertEqual(len(errors), 2)
        self.assertTrue(any("default-deny-all" in error for error in errors))
        self.assertTrue(any("allow-coredns-egress" in error for error in errors))

    def test_invalid_default_deny_does_not_satisfy_namespace_bundle(self):
        namespace = """\
apiVersion: v1
kind: Namespace
metadata:
  name: workloads
  labels:
    network-policy: default-deny
"""
        malformed_policy = """\
apiVersion: networking.k8s.io/v1
kind: NetworkPolicy
metadata:
  name: default-deny-all
  namespace: workloads
"""
        dns_policy = DNS_RULE_TEMPLATE.format(
            peers="""        - namespaceSelector:
            matchLabels:
              kubernetes.io/metadata.name: kube-system
          podSelector:
            matchLabels:
              k8s-app: kube-dns
"""
        )

        errors = validate_manifest_set(
            [
                ("namespace.yaml", namespace),
                ("default-deny.yaml", malformed_policy),
                ("dns.yaml", dns_policy),
            ]
        )
        self.assertTrue(any("must have a mapping spec" in error for error in errors))
        self.assertTrue(any("missing default-deny-all" in error for error in errors))

    def test_same_peer_combines_kube_system_and_coredns_selectors(self):
        document = DNS_RULE_TEMPLATE.format(
            peers="""        - namespaceSelector:
            matchLabels:
              kubernetes.io/metadata.name: kube-system
          podSelector:
            matchLabels:
              k8s-app: kube-dns
"""
        )

        self.assertEqual(validate_document(document, "valid.yaml"), [])

    def test_separate_to_items_are_rejected_as_or_not_and(self):
        document = DNS_RULE_TEMPLATE.format(
            peers="""        - namespaceSelector:
            matchLabels:
              kubernetes.io/metadata.name: kube-system
        - podSelector:
            matchLabels:
              k8s-app: kube-dns
"""
        )

        errors = validate_document(document, "split.yaml")
        self.assertEqual(len(errors), 1)
        self.assertIn("one peer with both namespaceSelector and podSelector", errors[0])

    def test_dns_peer_must_be_scoped_to_kube_system_coredns(self):
        document = DNS_RULE_TEMPLATE.format(
            peers="""        - namespaceSelector: {}
          podSelector:
            matchLabels:
              app: dns
"""
        )

        errors = validate_document(document, "broad.yaml")
        self.assertEqual(len(errors), 1)
        self.assertIn("kube-system CoreDNS", errors[0])

    def test_dns_allow_must_declare_egress_policy_type(self):
        document = DNS_RULE_TEMPLATE.replace(
            "policyTypes: [Egress]", "policyTypes: [Ingress]"
        )
        document = document.format(
            peers="""        - namespaceSelector:
            matchLabels:
              kubernetes.io/metadata.name: kube-system
          podSelector:
            matchLabels:
              k8s-app: kube-dns
"""
        )

        errors = validate_document(document, "ingress-only-dns.yaml")
        self.assertEqual(len(errors), 1)
        self.assertIn("must declare Egress", errors[0])

    def test_default_deny_covers_all_pods_and_both_directions(self):
        document = """\
apiVersion: networking.k8s.io/v1
kind: NetworkPolicy
metadata:
  name: default-deny-all
  namespace: workloads
spec:
  podSelector: {}
  policyTypes: [Ingress, Egress]
"""

        self.assertEqual(validate_document(document, "default-deny.yaml"), [])

    def test_default_deny_without_spec_is_not_counted_as_a_policy(self):
        document = """\
apiVersion: networking.k8s.io/v1
kind: NetworkPolicy
metadata:
  name: default-deny-all
  namespace: workloads
"""

        errors = validate_document(document, "missing-spec.yaml")
        self.assertEqual(len(errors), 1)
        self.assertIn("must have a mapping spec", errors[0])

    def test_default_deny_rejects_a_selector_or_missing_policy_direction(self):
        document = """\
apiVersion: networking.k8s.io/v1
kind: NetworkPolicy
metadata:
  name: default-deny-all
  namespace: workloads
spec:
  podSelector:
    matchLabels:
      app: only-some-pods
  policyTypes: [Ingress]
"""

        errors = validate_document(document, "partial-deny.yaml")
        self.assertEqual(len(errors), 2)
        self.assertTrue(any("empty podSelector" in error for error in errors))
        self.assertTrue(any("Ingress and Egress" in error for error in errors))

    def test_non_dns_egress_rule_is_not_rewritten_as_dns_policy(self):
        document = """\
apiVersion: networking.k8s.io/v1
kind: NetworkPolicy
metadata:
  name: allow-https
spec:
  podSelector: {}
  policyTypes: [Egress]
  egress:
    - to:
        - ipBlock:
            cidr: 192.0.2.1/32
      ports:
        - protocol: TCP
          port: 443
"""

        self.assertEqual(validate_document(document, "https.yaml"), [])

    def test_coredns_policy_rejects_unrestricted_egress(self):
        document = """\
apiVersion: networking.k8s.io/v1
kind: NetworkPolicy
metadata:
  name: allow-coredns-egress
  namespace: workloads
spec:
  podSelector: {}
  policyTypes: [Egress]
  egress:
    - to:
        - namespaceSelector:
            matchLabels:
              kubernetes.io/metadata.name: kube-system
          podSelector:
            matchLabels:
              k8s-app: kube-dns
"""

        errors = validate_document(document, "unrestricted-dns.yaml")
        self.assertEqual(len(errors), 1)
        self.assertIn("must limit every egress rule to DNS port 53", errors[0])

    def test_dns_policy_must_allow_both_udp_and_tcp(self):
        document = DNS_RULE_TEMPLATE.format(
            peers="""        - namespaceSelector:
            matchLabels:
              kubernetes.io/metadata.name: kube-system
          podSelector:
            matchLabels:
              k8s-app: kube-dns
"""
        ).replace("        - protocol: TCP\n          port: 53\n", "")

        errors = validate_document(document, "udp-only.yaml")
        self.assertEqual(len(errors), 1)
        self.assertIn("both UDP and TCP port 53", errors[0])


if __name__ == "__main__":
    unittest.main()
