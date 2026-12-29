#!/usr/bin/env python3
"""Kubernetes LimitedSwap / cgroup v2 pre-flight validator (issue #27057).

Before enabling memorySwap.swapBehavior: LimitedSwap on a node, verify the
host runs a unified cgroup v2 hierarchy, tmpfs mounts support noswap, and
latency-sensitive pods are Guaranteed QoS (or carry equal memory
request/limit) so swap cannot silently degrade them.
"""

import sys


def _memory(pod):
    res = pod.get("resources") or {}
    req = (res.get("requests") or {}).get("memory")
    lim = (res.get("limits") or {}).get("memory")
    return req, lim


def validate_preflight(node, pods=()):
    """node/pods are plain dicts mirroring the kubelet/pod fields.

    Return a list of findings; empty means LimitedSwap may be enabled.
    """
    findings = []
    node = node or {}
    behavior = node.get("swap_behavior")
    if behavior != "LimitedSwap":
        findings.append(
            f"swap_behavior is {behavior!r}, not 'LimitedSwap': this "
            "pre-flight only gates LimitedSwap enablement"
        )
    if node.get("cgroup_version") != 2:
        findings.append(
            f"cgroup_version is {node.get('cgroup_version')!r}: LimitedSwap "
            "requires the unified cgroup v2 hierarchy"
        )
    if not node.get("tmpfs_noswap"):
        findings.append(
            "tmpfs noswap support not confirmed: tmpfs pages would swap "
            "under LimitedSwap"
        )
    swap_total = node.get("swap_total_bytes")
    if not isinstance(swap_total, int) or swap_total <= 0:
        findings.append(
            "no swap space reported on the node: LimitedSwap "
            "would be a no-op or fail kubelet start"
        )
    for pod in pods or ():
        name = pod.get("name", "<unnamed>")
        if not pod.get("latency_sensitive"):
            continue
        req, lim = _memory(pod)
        guaranteed = pod.get("qos") == "Guaranteed"
        equal = req is not None and lim is not None and req == lim
        if not (guaranteed or equal):
            findings.append(
                f"latency-sensitive pod {name}: QoS is "
                f"{pod.get('qos')!r} and memory request/limit are "
                f"{req!r}/{lim!r}: require Guaranteed QoS or equal "
                "memory request and limit before LimitedSwap"
            )
        if equal and req in (0, "0"):
            findings.append(
                f"latency-sensitive pod {name}: zero memory request/limit "
                "is not a real bound"
            )
    return findings


def self_check():
    node = {
        "swap_behavior": "LimitedSwap",
        "cgroup_version": 2,
        "tmpfs_noswap": True,
        "swap_total_bytes": 1 << 30,
    }
    pod = {
        "name": "a",
        "latency_sensitive": True,
        "qos": "Guaranteed",
        "resources": {"requests": {"memory": "1Gi"}, "limits": {"memory": "1Gi"}},
    }
    assert validate_preflight(node, [pod]) == []
    assert validate_preflight({**node, "cgroup_version": 1}, [pod])
    return True


if __name__ == "__main__":
    if "--self-check" in sys.argv:
        self_check()
        print("k8s_limited_swap_preflight self-check ok")
