#!/usr/bin/env python3
"""kube-proxy nftables migration readiness preflight (#25667).

Checks, per node, before switching kube-proxy to nftables mode:
  * Linux kernel >= 5.13 (first kernel with the nftables features
    kube-proxy relies on);
  * no conntrack invalid-state drops
    (iptables_ct_state_invalid_dropped_packets_total) unless
    conntrack.tcpBeLiberal is enabled to tolerate them;
  * explicit nodePortAddresses when NodePort consumers sit on
    secondary NICs (the nftables mode otherwise only binds the
    primary node addresses).
"""

import ipaddress
import re

MIN_KERNEL = (5, 13)


def parse_kernel(version):
    """'6.8.0-31-generic' -> (6, 8); None when unparseable."""
    m = re.match(r"\s*(\d+)\.(\d+)(?:\.(\d+))?", str(version or ""))
    if not m:
        return None
    return (int(m.group(1)), int(m.group(2)))


def _finding(rule, node, message):
    return {"rule": rule, "node": node, "message": message}


def check_node(node):
    name = node.get("name", "<unnamed>")
    findings = []
    kernel = parse_kernel(node.get("kernel_version"))
    if kernel is None:
        findings.append(
            _finding(
                "kernel-unparseable",
                name,
                "kernel version %r not parseable; "
                "cannot prove >= 5.13" % node.get("kernel_version"),
            )
        )
    elif kernel < MIN_KERNEL:
        findings.append(
            _finding(
                "kernel-too-old",
                name,
                "kernel %d.%d < 5.13 required for kube-proxy nftables mode" % kernel,
            )
        )
    dropped = node.get("invalid_dropped_delta", 0) or 0
    if dropped > 0 and not node.get("conntrack_tcp_be_liberal"):
        findings.append(
            _finding(
                "conntrack-invalid-drops",
                name,
                "%s invalid-state packets dropped; fix the cause or set "
                "conntrack.tcpBeLiberal: true before migrating" % dropped,
            )
        )
    consumers = node.get("secondary_nic_nodeport_consumers") or []
    addresses = node.get("node_port_addresses") or []
    if consumers and not addresses:
        findings.append(
            _finding(
                "nodeport-addresses-missing",
                name,
                "secondary-NIC NodePort consumers %r but nodePortAddresses "
                "is empty; nftables mode would not bind those addresses"
                % (list(consumers),),
            )
        )
    for addr in addresses:
        try:
            net = ipaddress.ip_network(str(addr), strict=False)
        except ValueError:
            findings.append(
                _finding(
                    "nodeport-address-invalid",
                    name,
                    "nodePortAddresses entry %r is not an IP or CIDR" % (addr,),
                )
            )
            continue
        if net.prefixlen == 0:
            findings.append(
                _finding(
                    "nodeport-address-wildcard",
                    name,
                    "nodePortAddresses entry %r matches every address; "
                    "name the secondary-NIC ranges explicitly" % (addr,),
                )
            )
    return findings


def check_cluster(nodes):
    """All findings across nodes; empty cluster is never ready."""
    if not nodes:
        return [_finding("no-nodes", None, "no nodes supplied; readiness unproven")]
    findings = []
    for node in nodes:
        findings.extend(check_node(node))
    return findings


def ready(nodes):
    return not check_cluster(nodes)


def main():
    good = [
        {
            "name": "node-a",
            "kernel_version": "6.8.0",
            "invalid_dropped_delta": 0,
            "secondary_nic_nodeport_consumers": ["ingress"],
            "node_port_addresses": ["10.0.1.0/24"],
        }
    ]
    assert ready(good)
    assert not ready([dict(good[0], kernel_version="5.10.0")])
    print("k8s_kube_proxy_nftables_preflight: ok")


if __name__ == "__main__":
    main()
