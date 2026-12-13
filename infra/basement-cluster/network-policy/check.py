#!/usr/bin/env python3
"""Check scoped CoreDNS egress in Kubernetes NetworkPolicy YAML.

Usage: python3 check.py PATH [PATH...]
Requires PyYAML. This checker is intentionally narrow: DNS port 53 peers
must combine the kube-system namespace and CoreDNS pod selectors in one
NetworkPolicyPeer. Kubernetes ORs separate `to` list entries; it ANDs the
selectors within one peer. Namespaces labeled `network-policy: default-deny`
require both `default-deny-all` and `allow-coredns-egress` policies in the
checked manifest set.
"""

from __future__ import annotations

import argparse
import sys
from pathlib import Path
from typing import Any

import yaml

DNS_NAMESPACE_KEY = "kubernetes.io/metadata.name"
DNS_NAMESPACE = "kube-system"
DNS_POD_KEY = "k8s-app"
DNS_POD = "kube-dns"
DNS_PORT = 53
DNS_PROTOCOLS = {"TCP", "UDP"}
WORKLOAD_POLICY_LABEL = "network-policy"
WORKLOAD_POLICY_VALUE = "default-deny"


def _port_protocol(port: Any) -> tuple[Any, str | None]:
    if not isinstance(port, dict):
        return None, None
    number = port.get("port")
    protocol = port.get("protocol", "TCP")
    return number, protocol.upper() if isinstance(protocol, str) else None


def _dns_rule_ports(rule: dict[str, Any]) -> tuple[bool, set[str], bool]:
    ports = rule.get("ports")
    if not isinstance(ports, list):
        return False, set(), False

    has_dns = False
    has_non_dns = False
    protocols: set[str] = set()
    for item in ports:
        number, protocol = _port_protocol(item)
        if number == DNS_PORT:
            has_dns = True
            if protocol in DNS_PROTOCOLS:
                protocols.add(protocol)
            else:
                has_non_dns = True
        else:
            has_non_dns = True
    return has_dns, protocols, has_non_dns


def _is_scoped_coredns_peer(peer: Any) -> bool:
    if not isinstance(peer, dict) or set(peer) != {"namespaceSelector", "podSelector"}:
        return False
    namespace = peer.get("namespaceSelector")
    pod = peer.get("podSelector")
    if not isinstance(namespace, dict) or not isinstance(pod, dict):
        return False
    namespace_labels = namespace.get("matchLabels")
    pod_labels = pod.get("matchLabels")
    return (
        isinstance(namespace_labels, dict)
        and namespace_labels.get(DNS_NAMESPACE_KEY) == DNS_NAMESPACE
        and isinstance(pod_labels, dict)
        and pod_labels.get(DNS_POD_KEY) == DNS_POD
    )


def validate_document(text: str, source: str) -> list[str]:
    """Return violations for DNS rules; unrelated YAML documents are ignored."""
    try:
        documents = list(yaml.safe_load_all(text))
    except yaml.YAMLError as error:
        return [f"{source}: invalid YAML: {error}"]

    errors: list[str] = []
    for document_number, document in enumerate(documents, start=1):
        if not isinstance(document, dict) or document.get("kind") != "NetworkPolicy":
            continue
        metadata = document.get("metadata")
        policy_name = metadata.get("name") if isinstance(metadata, dict) else None
        spec = document.get("spec")
        if not isinstance(spec, dict):
            if policy_name in {"default-deny-all", "allow-coredns-egress"}:
                errors.append(
                    f"{source}: document {document_number}: {policy_name} must have a mapping spec"
                )
            continue
        if policy_name == "default-deny-all":
            if spec.get("podSelector") != {}:
                errors.append(
                    f"{source}: document {document_number}: default-deny-all must select all pods with an empty podSelector"
                )
            policy_types = spec.get("policyTypes")
            if not isinstance(policy_types, list) or not {"Ingress", "Egress"}.issubset(
                policy_types
            ):
                errors.append(
                    f"{source}: document {document_number}: default-deny-all must include Ingress and Egress in policyTypes"
                )
            if spec.get("ingress") or spec.get("egress"):
                errors.append(
                    f"{source}: document {document_number}: default-deny-all must not add allow rules"
                )
        egress = spec.get("egress", [])
        if not isinstance(egress, list):
            continue

        dns_protocols: set[str] = set()
        dns_rule_count = 0
        for rule_number, rule in enumerate(egress, start=1):
            if not isinstance(rule, dict):
                continue
            has_dns, protocols, has_non_dns = _dns_rule_ports(rule)
            location = f"{source}: document {document_number} egress rule {rule_number}"
            if policy_name == "allow-coredns-egress" and (not has_dns or has_non_dns):
                errors.append(
                    f"{location}: allow-coredns-egress must limit every egress rule to DNS port 53"
                )
            if not has_dns:
                continue
            dns_rule_count += 1
            dns_protocols.update(protocols)
            if has_non_dns:
                errors.append(
                    f"{location}: DNS port 53 must be separated from non-DNS ports"
                )

            peers = rule.get("to")
            if (
                not isinstance(peers, list)
                or len(peers) != 1
                or not _is_scoped_coredns_peer(peers[0])
            ):
                errors.append(
                    f"{location}: DNS egress must use one peer with both namespaceSelector "
                    "and podSelector, targeting kube-system CoreDNS"
                )

        if dns_rule_count:
            policy_types = spec.get("policyTypes")
            if not isinstance(policy_types, list) or "Egress" not in policy_types:
                errors.append(
                    f"{source}: document {document_number}: DNS allowance must declare Egress in policyTypes"
                )
            if dns_protocols != DNS_PROTOCOLS:
                errors.append(
                    f"{source}: document {document_number}: DNS egress must explicitly allow both UDP and TCP port 53"
                )
    return errors


def _is_valid_default_deny_policy(document: dict[str, Any]) -> bool:
    spec = document.get("spec")
    policy_types = spec.get("policyTypes") if isinstance(spec, dict) else None
    return (
        isinstance(spec, dict)
        and spec.get("podSelector") == {}
        and isinstance(policy_types, list)
        and {"Ingress", "Egress"}.issubset(policy_types)
        and not spec.get("ingress")
        and not spec.get("egress")
    )


def _is_valid_coredns_egress_policy(document: dict[str, Any]) -> bool:
    spec = document.get("spec")
    if not isinstance(spec, dict):
        return False
    policy_types = spec.get("policyTypes")
    if not isinstance(policy_types, list) or "Egress" not in policy_types:
        return False
    egress = spec.get("egress")
    if not isinstance(egress, list) or not egress:
        return False

    protocols: set[str] = set()
    for rule in egress:
        if not isinstance(rule, dict):
            return False
        has_dns, rule_protocols, has_non_dns = _dns_rule_ports(rule)
        peers = rule.get("to")
        if (
            not has_dns
            or has_non_dns
            or not isinstance(peers, list)
            or len(peers) != 1
            or not _is_scoped_coredns_peer(peers[0])
        ):
            return False
        protocols.update(rule_protocols)
    return protocols == DNS_PROTOCOLS


def validate_manifest_set(manifests: list[tuple[str, str]]) -> list[str]:
    """Validate policies and require a deny plus DNS allowance per marked workload namespace."""
    errors: list[str] = []
    workload_namespaces: set[str] = set()
    default_deny_namespaces: set[str] = set()
    dns_allow_namespaces: set[str] = set()

    for source, text in manifests:
        errors.extend(validate_document(text, source))
        try:
            documents = list(yaml.safe_load_all(text))
        except yaml.YAMLError:
            continue

        for document in documents:
            if not isinstance(document, dict):
                continue
            metadata = document.get("metadata")
            if not isinstance(metadata, dict):
                continue
            if document.get("kind") == "Namespace":
                labels = metadata.get("labels")
                if (
                    isinstance(labels, dict)
                    and labels.get(WORKLOAD_POLICY_LABEL) == WORKLOAD_POLICY_VALUE
                ):
                    name = metadata.get("name")
                    if isinstance(name, str) and name:
                        workload_namespaces.add(name)
                continue
            if document.get("kind") != "NetworkPolicy":
                continue

            namespace = metadata.get("namespace")
            name = metadata.get("name")
            if not isinstance(namespace, str) or not isinstance(name, str):
                continue
            if name == "default-deny-all" and _is_valid_default_deny_policy(document):
                default_deny_namespaces.add(namespace)
            if name == "allow-coredns-egress" and _is_valid_coredns_egress_policy(
                document
            ):
                dns_allow_namespaces.add(namespace)

    for namespace in sorted(workload_namespaces):
        if namespace not in default_deny_namespaces:
            errors.append(
                f"workload namespace {namespace}: missing default-deny-all NetworkPolicy"
            )
        if namespace not in dns_allow_namespaces:
            errors.append(
                f"workload namespace {namespace}: missing allow-coredns-egress NetworkPolicy"
            )
    return errors


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "paths", nargs="+", type=Path, help="NetworkPolicy YAML files to check"
    )
    args = parser.parse_args(argv)

    errors: list[str] = []
    manifests: list[tuple[str, str]] = []
    for path in args.paths:
        try:
            manifests.append((str(path), path.read_text(encoding="utf-8")))
        except OSError as error:
            errors.append(f"{path}: cannot read file: {error}")
    errors.extend(validate_manifest_set(manifests))

    for error in errors:
        print(f"FAIL: {error}", file=sys.stderr)
    if errors:
        return 1
    print(f"network-policy-check: OK — {len(manifests)} file(s)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
