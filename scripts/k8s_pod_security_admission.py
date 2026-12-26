#!/usr/bin/env python3
"""Version-pinned Pod Security Admission checker (#24069).

Workload namespaces: enforce=baseline, warn/audit=restricted, every mode
pinned to the cluster minor version (pod-security.kubernetes.io/<mode>-version
= v1.<minor>) so a cluster upgrade cannot silently tighten enforcement.
Containers: numeric non-root UID, RuntimeDefault (or Localhost) seccomp,
no privilege escalation, drop ALL capabilities (restricted).
"""

import sys

PREFIX = "pod-security.kubernetes.io/"


def validate_namespace_labels(labels, cluster_minor):
    errors = []
    want = {"enforce": "baseline", "warn": "restricted", "audit": "restricted"}
    for mode, level in want.items():
        got = labels.get(PREFIX + mode)
        if got != level:
            errors.append(f"{mode} must be {level}, got {got!r}")
        version = labels.get(PREFIX + mode + "-version")
        if version != f"v1.{cluster_minor}":
            errors.append(
                f"{mode}-version must pin v1.{cluster_minor}, got {version!r}"
            )
    return errors


def validate_container(name, security_context):
    errors = []
    sc = security_context or {}
    if sc.get("runAsNonRoot") is not True:
        errors.append(f"{name}: runAsNonRoot must be true")
    uid = sc.get("runAsUser")
    if not isinstance(uid, int) or uid == 0:
        errors.append(f"{name}: runAsUser must be a numeric non-root UID, got {uid!r}")
    seccomp = (sc.get("seccompProfile") or {}).get("type")
    if seccomp not in ("RuntimeDefault", "Localhost"):
        errors.append(
            f"{name}: seccompProfile must be RuntimeDefault/Localhost, got {seccomp!r}"
        )
    if sc.get("allowPrivilegeEscalation") is not False:
        errors.append(f"{name}: allowPrivilegeEscalation must be false")
    drop = ((sc.get("capabilities") or {}).get("drop")) or []
    if "ALL" not in drop:
        errors.append(f"{name}: capabilities.drop must include ALL (restricted)")
    return errors


def compliant_labels(cluster_minor):
    labels = {}
    for mode, level in (
        ("enforce", "baseline"),
        ("warn", "restricted"),
        ("audit", "restricted"),
    ):
        labels[PREFIX + mode] = level
        labels[PREFIX + mode + "-version"] = f"v1.{cluster_minor}"
    return labels


def main():
    assert validate_namespace_labels(compliant_labels(32), 32) == []
    assert validate_namespace_labels(compliant_labels(31), 32)
    good = {
        "runAsNonRoot": True,
        "runAsUser": 10001,
        "seccompProfile": {"type": "RuntimeDefault"},
        "allowPrivilegeEscalation": False,
        "capabilities": {"drop": ["ALL"]},
    }
    assert validate_container("app", good) == []
    assert validate_container("app", {})
    print("k8s_pod_security_admission: ok")
    return 0


if __name__ == "__main__":
    sys.exit(main())
