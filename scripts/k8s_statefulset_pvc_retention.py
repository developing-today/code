#!/usr/bin/env python3
"""StatefulSet persistentVolumeClaimRetentionPolicy defaults (#27093).

On Kubernetes v1.32+ every StatefulSet should carry an explicit retention
policy. The safe default is ``whenDeleted: Retain`` (deleting the workload
never deletes data-bearing PVCs) and ``whenScaled: Delete`` only where
scale-down PVC cleanup is verified safe for that workload; otherwise
``whenScaled: Retain`` with the exception documented.
"""

from __future__ import annotations

import sys

MIN_VERSION = (1, 32)
VALID_POLICIES = frozenset({"Retain", "Delete"})


def version_ok(version: tuple[int, int]) -> bool:
    return tuple(version) >= MIN_VERSION


def check_statefulset(
    manifest: dict,
    k8s_version: tuple[int, int],
    scale_delete_safe: bool = False,
    exception_documented: bool = False,
) -> list[str]:
    findings: list[str] = []
    if manifest.get("kind") != "StatefulSet":
        return ["kind must be StatefulSet"]
    if not version_ok(k8s_version):
        findings.append(f"Kubernetes {k8s_version} predates v1.32 retention policy GA")
    spec = manifest.get("spec") or {}
    policy = spec.get("persistentVolumeClaimRetentionPolicy")
    if not policy:
        return findings + ["persistentVolumeClaimRetentionPolicy must be explicit"]
    when_deleted = policy.get("whenDeleted")
    when_scaled = policy.get("whenScaled")
    for field, value in (("whenDeleted", when_deleted), ("whenScaled", when_scaled)):
        if value not in VALID_POLICIES:
            findings.append(f"{field} must be Retain or Delete, got {value!r}")
    if when_deleted == "Delete" and not exception_documented:
        findings.append("whenDeleted: Delete needs a documented exception")
    if when_scaled == "Delete" and not scale_delete_safe:
        findings.append("whenScaled: Delete only where verified safe for the workload")
    if when_scaled == "Retain" and scale_delete_safe and not exception_documented:
        findings.append(
            "whenScaled: Retain leaves orphaned PVCs on scale-down; "
            "use Delete or document the exception"
        )
    return findings


def simulate_scale(
    policy: dict, replicas_before: int, replicas_after: int
) -> dict:
    """PVC ordinals retained/deleted when scaling a StatefulSet."""
    if replicas_before < 0 or replicas_after < 0:
        raise ValueError("replica counts must be non-negative")
    if replicas_after >= replicas_before:
        return {"deleted": [], "orphaned": []}
    removed = list(range(replicas_after, replicas_before))
    if policy.get("whenScaled") == "Delete":
        return {"deleted": removed, "orphaned": []}
    return {"deleted": [], "orphaned": removed}


def simulate_delete(policy: dict, replicas: int) -> dict:
    ordinals = list(range(replicas))
    if policy.get("whenDeleted") == "Delete":
        return {"deleted": ordinals, "retained": []}
    return {"deleted": [], "retained": ordinals}


def main(argv: list[str]) -> int:
    default = {"whenDeleted": "Retain", "whenScaled": "Delete"}
    print(f"default={default} scale 3->1: {simulate_scale(default, 3, 1)}")
    print(f"delete: {simulate_delete(default, 3)}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
