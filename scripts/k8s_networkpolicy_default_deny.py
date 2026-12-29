#!/usr/bin/env python3
"""Namespace default-deny NetworkPolicy checker (#24038).

Namespaces labelled network-policy=default-deny must carry a default-deny
ingress+egress policy and a scoped CoreDNS egress policy (kube-system +
k8s-app=kube-dns in ONE peer item -- splitting them into two list items
turns AND into OR and opens egress to every pod in kube-system and every
kube-dns-labelled pod anywhere). DNS egress is UDP+TCP 53 only.
"""

import sys

LABEL = "network-policy"
LABEL_VALUE = "default-deny"


def _is_default_deny(pol):
    spec = pol.get("spec", {})
    return (
        spec.get("podSelector") == {}
        and set(spec.get("policyTypes", [])) >= {"Ingress", "Egress"}
        and not spec.get("ingress")
        and not spec.get("egress")
    )


def _dns_peers(pol):
    peers = []
    for rule in pol.get("spec", {}).get("egress", []) or []:
        for peer in rule.get("to", []) or []:
            peers.append((peer, rule.get("ports", []) or []))
    return peers


def validate_namespace(name, labels, policies):
    errors = []
    if labels.get(LABEL) != LABEL_VALUE:
        return errors  # not opted in
    if not any(_is_default_deny(p) for p in policies):
        errors.append(f"{name}: missing default-deny ingress+egress policy")
    dns_ok = False
    for pol in policies:
        for peer, ports in _dns_peers(pol):
            ns = peer.get("namespaceSelector", {}).get("matchLabels", {})
            pod = peer.get("podSelector", {}).get("matchLabels", {})
            if (
                ns.get("kubernetes.io/metadata.name") == "kube-system"
                and pod.get("k8s-app") == "kube-dns"
            ):
                protos = {(p.get("protocol"), p.get("port")) for p in ports}
                if protos >= {("UDP", 53), ("TCP", 53)} and len(protos) == 2:
                    dns_ok = True
                else:
                    errors.append(f"{name}: CoreDNS egress must be exactly UDP+TCP 53")
            elif (
                ns.get("kubernetes.io/metadata.name") == "kube-system"
                or pod.get("k8s-app") == "kube-dns"
            ):
                errors.append(
                    f"{name}: selector split (AND vs OR) -- namespaceSelector and podSelector must share one peer item"
                )
    if not dns_ok:
        errors.append(
            f"{name}: missing scoped CoreDNS egress (kube-system/kube-dns UDP+TCP 53)"
        )
    return errors


def seed_policies(namespace):
    return [
        {
            "apiVersion": "networking.k8s.io/v1",
            "kind": "NetworkPolicy",
            "metadata": {"name": "default-deny-all", "namespace": namespace},
            "spec": {"podSelector": {}, "policyTypes": ["Ingress", "Egress"]},
        },
        {
            "apiVersion": "networking.k8s.io/v1",
            "kind": "NetworkPolicy",
            "metadata": {"name": "allow-dns-egress", "namespace": namespace},
            "spec": {
                "podSelector": {},
                "policyTypes": ["Egress"],
                "egress": [
                    {
                        "to": [
                            {
                                "namespaceSelector": {
                                    "matchLabels": {
                                        "kubernetes.io/metadata.name": "kube-system"
                                    }
                                },
                                "podSelector": {"matchLabels": {"k8s-app": "kube-dns"}},
                            }
                        ],
                        "ports": [
                            {"protocol": "UDP", "port": 53},
                            {"protocol": "TCP", "port": 53},
                        ],
                    }
                ],
            },
        },
    ]


def main():
    labels = {LABEL: LABEL_VALUE}
    assert validate_namespace("workloads", labels, seed_policies("workloads")) == []
    assert validate_namespace("other", {}, []) == []
    assert validate_namespace("workloads", labels, [])
    print("k8s_networkpolicy_default_deny: ok")
    return 0


if __name__ == "__main__":
    sys.exit(main())
