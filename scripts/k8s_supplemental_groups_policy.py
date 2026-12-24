#!/usr/bin/env python3
"""supplementalGroupsPolicy: Strict enforcement checks (KEP-3619, #26945).

By default (Merge) a container also receives the supplemental groups
listed for its user in the image's /etc/group.  On shared NFS/hostPath
volumes those implicit GIDs silently widen file access across
tenants.  Strict drops the implicit groups, keeping only the GIDs
declared in the pod spec (supplementalGroups, fsGroup, runAsGroup).

Strict is only safe once implicit dependencies are known: a group
present in ContainerStatus user.linux.supplementalGroups but not
declared in the spec is an implicit /etc/group dependency that would
break (or, under Merge, a silent access widening).  Node support
requires containerd v2.0+ or CRI-O v1.31+.
"""

from __future__ import annotations

import re

SHARED_VOLUME_TYPES = ("nfs", "hostPath")
_RUNTIME_MINIMUMS = {"containerd": (2, 0), "cri-o": (1, 31)}


def _finding(severity: str, code: str, message: str) -> dict:
    return {"severity": severity, "code": code, "message": message}


def shared_volumes(pod_spec: dict) -> list[str]:
    names = []
    for volume in pod_spec.get("volumes") or []:
        if any(kind in volume for kind in SHARED_VOLUME_TYPES):
            names.append(volume.get("name", "<unnamed>"))
    return names


def declared_groups(pod_spec: dict) -> set[int]:
    context = pod_spec.get("securityContext") or {}
    groups = {int(g) for g in context.get("supplementalGroups") or []}
    for field in ("fsGroup", "runAsGroup"):
        if context.get(field) is not None:
            groups.add(int(context[field]))
    for container in pod_spec.get("containers") or []:
        cctx = container.get("securityContext") or {}
        if cctx.get("runAsGroup") is not None:
            groups.add(int(cctx["runAsGroup"]))
    return groups


def runtime_supports_strict(runtime: str, version: str) -> bool:
    minimum = _RUNTIME_MINIMUMS.get(runtime.strip().lower())
    if minimum is None:
        return False
    match = re.search(r"(\d+)\.(\d+)", version or "")
    if not match:
        return False
    return (int(match.group(1)), int(match.group(2))) >= minimum


def validate_pod(
    pod_spec: dict,
    *,
    runtime: str | None = None,
    runtime_version: str | None = None,
    status_supplemental_groups: list[int] | None = None,
) -> list[dict]:
    """Audit one pod spec; returns finding dicts (empty = compliant)."""
    findings: list[dict] = []
    context = pod_spec.get("securityContext") or {}
    policy = context.get("supplementalGroupsPolicy")
    shared = shared_volumes(pod_spec)

    if policy is not None and policy not in ("Strict", "Merge"):
        findings.append(
            _finding(
                "error",
                "bad-policy-value",
                f"supplementalGroupsPolicy {policy!r} is not "
                "Strict or Merge",
            )
        )
    if shared and policy != "Strict":
        findings.append(
            _finding(
                "error",
                "shared-volume-not-strict",
                "pod mounts shared volume(s) "
                + ", ".join(shared)
                + f" but supplementalGroupsPolicy is {policy!r}, "
                "not Strict; implicit /etc/group GIDs widen access",
            )
        )
    for container in pod_spec.get("containers") or []:
        cpolicy = (container.get("securityContext") or {}).get(
            "supplementalGroupsPolicy"
        )
        if cpolicy is not None and cpolicy != "Strict" and shared:
            findings.append(
                _finding(
                    "error",
                    "container-not-strict",
                    f"container {container.get('name', '?')} sets "
                    f"supplementalGroupsPolicy {cpolicy!r} on a pod "
                    "with shared volumes",
                )
            )

    if status_supplemental_groups is not None:
        implicit = sorted(
            {int(g) for g in status_supplemental_groups}
            - declared_groups(pod_spec)
        )
        if implicit and policy == "Strict":
            findings.append(
                _finding(
                    "error",
                    "implicit-group-dependency",
                    f"status groups {implicit} are not declared in "
                    "the spec; under Strict they come only from "
                    "/etc/group and will be dropped",
                )
            )
        elif implicit:
            findings.append(
                _finding(
                    "warning",
                    "implicit-groups-merged",
                    f"status groups {implicit} are implicit "
                    "/etc/group GIDs merged into the container",
                )
            )

    if policy == "Strict" and runtime is not None:
        if not runtime_supports_strict(runtime, runtime_version or ""):
            findings.append(
                _finding(
                    "error",
                    "runtime-too-old",
                    f"{runtime} {runtime_version} does not support "
                    "supplementalGroupsPolicy (need containerd "
                    "v2.0+ or CRI-O v1.31+)",
                )
            )
    return findings


def main() -> int:
    print("k8s-supplemental-groups-policy ok")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
