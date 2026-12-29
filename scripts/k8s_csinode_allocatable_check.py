#!/usr/bin/env python3
"""CSINode allocatable.count + topologyKeys scheduler validation.

Issue #25885: the scheduler's volume-limit check must honour
CSINode.spec.drivers[].allocatable.count per driver: each unique
shared/mounted volume counts once per node (a volume mounted by
several containers/pods is one attachment), an omitted count means
unbounded (not zero), and dynamic provisioning must forward the
driver's topologyKeys as node labels or WaitForFirstConsumer volumes
provision in the wrong topology segment.
"""

from __future__ import annotations


def driver_limits(csinode: dict) -> dict:
    """driver name -> count limit, or None when omitted (unbounded)."""
    limits = {}
    for driver in (csinode.get("spec") or {}).get("drivers") or []:
        allocatable = driver.get("allocatable") or {}
        limits[driver.get("name")] = allocatable.get("count")
    return limits


def count_node_volumes(pods: list[dict]) -> dict:
    """driver -> set of unique volume identities attached on the node.

    Each pod volume is {driver, claim} (claim = PVC identity); the same
    claim mounted by many pods/containers is one attachment.
    """
    seen: dict[str, set] = {}
    for pod in pods:
        for volume in pod.get("volumes") or []:
            driver = volume.get("driver")
            claim = volume.get("claim") or volume.get("name")
            if driver and claim:
                seen.setdefault(driver, set()).add(claim)
    return seen


def check_node(
    csinode: dict,
    pods: list[dict],
    *,
    node_labels: dict | None = None,
    topology_keys: dict | None = None,
) -> dict:
    """topology_keys: driver -> [label keys] the driver advertises."""
    findings: list[str] = []
    limits = driver_limits(csinode)
    attached = count_node_volumes(pods)
    for driver, claims in sorted(attached.items()):
        if driver not in limits:
            findings.append(
                f"volumes for driver {driver!r} attached but "
                "the driver is absent from CSINode; scheduler "
                "has no allocatable accounting for it"
            )
            continue
        limit = limits[driver]
        if limit is None:
            continue  # omitted count = unbounded, never zero
        if not isinstance(limit, int) or isinstance(limit, bool) or limit < 0:
            findings.append(
                f"driver {driver!r}: allocatable.count "
                f"{limit!r} is not a non-negative integer"
            )
        elif len(claims) > limit:
            findings.append(
                f"driver {driver!r}: {len(claims)} unique volumes "
                f"attached exceeds allocatable.count {limit}"
            )
    labels = node_labels or {}
    for driver, keys in sorted((topology_keys or {}).items()):
        for key in keys or []:
            if key not in labels:
                findings.append(
                    f"driver {driver!r}: topologyKey {key!r} not present "
                    "as a node label; dynamic provisioning cannot forward "
                    "it and may place the volume in the wrong segment"
                )
    return {"ok": not findings, "findings": findings}


if __name__ == "__main__":
    node = {
        "spec": {
            "drivers": [
                {"name": "ebs.csi.aws.com", "allocatable": {"count": 2}},
                {"name": "efs.csi.aws.com"},
            ]
        }
    }
    pods = [
        {
            "volumes": [
                {"driver": "ebs.csi.aws.com", "claim": "a"},
                {"driver": "ebs.csi.aws.com", "claim": "a"},
                {"driver": "efs.csi.aws.com", "claim": "x"},
            ]
        }
    ]
    assert check_node(node, pods)["ok"]
    print("k8s_csinode_allocatable_check self-check ok")
