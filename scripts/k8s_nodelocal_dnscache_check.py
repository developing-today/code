#!/usr/bin/env python3
"""NodeLocal DNSCache manifest check (#25746).

NodeLocal DNSCache runs a per-node CoreDNS cache bound to a
node-local address (default 169.254.20.10, plus an IPv6 link-local
when dual-stack).  Three failure shapes recur:

* IPVS clusters: kube-proxy in IPVS mode must bind ONLY the
  node-local address.  Also binding the CoreDNS ClusterIP makes
  the dummy interface fight IPVS's virtual server and breaks
  service DNS node-wide.  (iptables mode is the mode that binds
  the ClusterIP as well.)
* Upstream queries must upgrade to TCP (Corefile `force_tcp` in
  the forward block) so truncated/large answers and conntrack
  pressure do not silently degrade to repeated UDP retries.
* IPv6 addresses in CoreDNS config must be bracketed
  ([fd00::10]:53); a bare IPv6 literal is parsed as host:port
  garbage.
"""
from __future__ import annotations

import ipaddress
import re

DEFAULT_NODE_LOCAL = ("169.254.20.10",)
DEFAULT_COREDNS_CLUSTER_IP = "10.96.0.10"


class NodeLocalError(ValueError):
    pass


def _is_ipv6(token):
    try:
        return isinstance(ipaddress.ip_address(token),
                          ipaddress.IPv6Address)
    except ValueError:
        return False


def find_bind_addresses(text):
    """Addresses from Corefile `bind` lines and -localip flags."""
    addrs = []
    for m in re.finditer(r"^\s*bind\s+(.+)$", text, re.M):
        addrs.extend(m.group(1).split())
    for m in re.finditer(r"-localip[= ](\S+)", text):
        addrs.extend(a for a in m.group(1).split(",") if a)
    return addrs


def find_forward_targets(text):
    targets = []
    for m in re.finditer(r"^\s*forward\s+\.\s+(.+)$", text, re.M):
        for tok in m.group(1).split():
            if tok in ("{", "}"):
                break
            targets.append(tok)
    return targets


def _unbracketed_ipv6(token):
    """True for a bare IPv6 literal (optionally with a port glued
    on, which is exactly the ambiguity bracketing exists to fix)."""
    if token.startswith("["):
        return False
    if _is_ipv6(token):
        return True
    # fd00::10:53 -- host part is IPv6, trailing :port unparseable
    head, _, tail = token.rpartition(":")
    return bool(head) and tail.isdigit() and _is_ipv6(head)


def audit_text(text, kube_proxy_mode="iptables",
               coredns_cluster_ip=DEFAULT_COREDNS_CLUSTER_IP,
               node_local_ips=DEFAULT_NODE_LOCAL):
    findings = []
    if kube_proxy_mode not in ("iptables", "ipvs", "nftables"):
        raise NodeLocalError(
            f"kube_proxy_mode {kube_proxy_mode!r} unknown")
    binds = find_bind_addresses(text)
    if not binds:
        findings.append("nodelocal-no-bind-address")
    for addr in binds:
        bare = addr.strip("[]")
        if _unbracketed_ipv6(addr):
            findings.append("nodelocal-ipv6-unbracketed")
        if kube_proxy_mode == "ipvs" and bare == coredns_cluster_ip:
            findings.append("nodelocal-ipvs-binds-coredns-clusterip")
        if bare not in node_local_ips and bare != coredns_cluster_ip \
                and not _is_ipv6(bare):
            findings.append("nodelocal-bind-not-node-local")
    for target in find_forward_targets(text):
        if _unbracketed_ipv6(target):
            findings.append("nodelocal-ipv6-unbracketed")
    if "force_tcp" not in text:
        findings.append("nodelocal-upstream-not-force-tcp")
    # De-duplicate, preserving order.
    return list(dict.fromkeys(findings))


def audit_manifest(manifest, **kwargs):
    """Audit a parsed DaemonSet/ConfigMap-ish dict by rendering the
    string leaves that carry Corefile/args and reusing audit_text."""
    chunks = []

    def walk(node):
        if isinstance(node, str):
            chunks.append(node)
        elif isinstance(node, dict):
            for value in node.values():
                walk(value)
        elif isinstance(node, (list, tuple)):
            for value in node:
                walk(value)

    walk(manifest)
    return audit_text("\n".join(chunks), **kwargs)


def _self_check():
    good = ("bind 169.254.20.10 [fd00::10]\n"
            "forward . 10.96.0.10 {\n  force_tcp\n}\n")
    assert audit_text(good, kube_proxy_mode="ipvs",
                      node_local_ips=("169.254.20.10", "fd00::10")) == []
    bad = "bind 10.96.0.10 fd00::10\nforward . fd00::53\n"
    got = audit_text(bad, kube_proxy_mode="ipvs")
    assert "nodelocal-ipvs-binds-coredns-clusterip" in got, got
    assert "nodelocal-ipv6-unbracketed" in got, got
    assert "nodelocal-upstream-not-force-tcp" in got, got
    print("k8s_nodelocal_dnscache_check self-check ok")


if __name__ == "__main__":
    _self_check()
