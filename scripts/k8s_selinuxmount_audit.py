#!/usr/bin/env python3
"""Pre-upgrade audit for Kubernetes SELinuxMount conflicts (issue #26990).

Before enabling SELinuxMount (KEP-1710) on an SELinux-enforcing
cluster, the selinux-warning-controller must be running and its
``selinux_warning_controller_selinux_volume_conflict`` metric
inspected: multi-Pod shared volumes whose Pods request different
SELinux levels need ``seLinuxChangePolicy: Recursive`` or aligned
``seLinuxOptions.level`` values, otherwise mounts can fail or churn
labels once the gate is on. This module audits a collected snapshot
of that state and returns stable finding codes; empty means the
gate may be enabled.
"""

from __future__ import annotations

CONFLICT_METRIC = "selinux_warning_controller_selinux_volume_conflict"
VALID_POLICIES = {"Recursive", "MountOption"}


def _conflict_findings(conflict):
    findings = []
    volume = conflict.get("volume") or "<unnamed>"
    pods = conflict.get("pods") or []
    levels = conflict.get("levels")
    policy = conflict.get("se_linux_change_policy")
    if policy is not None and policy not in VALID_POLICIES:
        findings.append(f"unknown-change-policy:{volume}")
    if len(pods) < 2:
        # A conflict needs at least two Pods sharing the volume;
        # a lone entry is stale controller state, not a blocker,
        # but it must not be silently counted as audited.
        findings.append(f"stale-single-pod-conflict:{volume}")
        return findings
    if not levels:
        findings.append(f"levels-unreported:{volume}")
        return findings
    distinct = {level for level in levels if level}
    if len(distinct) != len([level for level in levels if level]):
        pass  # duplicate levels are fine; only divergence matters
    if len(distinct) > 1 and policy != "Recursive":
        findings.append(f"recursive-policy-or-align-levels:{volume}")
    if any(not level for level in levels):
        findings.append(f"missing-pod-level:{volume}")
    return findings


def audit_selinuxmount_readiness(record):
    """Return finding codes for one cluster snapshot.

    Expected keys: selinux_enforcing (bool), feature_gate_enabled
    (bool), warning_controller_enabled (bool), metric_name (str),
    metric_value (int|None), conflicts (list of {volume, pods,
    levels, se_linux_change_policy}).
    """
    findings = []
    if not record.get("selinux_enforcing"):
        # SELinuxMount only matters where SELinux is enforcing;
        # auditing a permissive cluster proves nothing.
        findings.append("selinux-not-enforcing")
    if not record.get("warning_controller_enabled"):
        findings.append("warning-controller-not-enabled")
    if record.get("metric_name") != CONFLICT_METRIC:
        findings.append("conflict-metric-not-inspected")
    conflicts = record.get("conflicts")
    if conflicts is None:
        findings.append("conflicts-uncollected")
        conflicts = []
    metric_value = record.get("metric_value")
    if metric_value is None:
        findings.append("conflict-metric-value-missing")
    elif metric_value < 0:
        findings.append("conflict-metric-value-negative")
    elif metric_value != len(conflicts):
        # The scraped metric and the enumerated conflicts must
        # agree, or part of the conflict set was not audited.
        findings.append("conflict-count-mismatch")
    seen = set()
    for conflict in conflicts:
        volume = conflict.get("volume")
        if volume in seen:
            findings.append(f"duplicate-conflict-entry:{volume}")
        seen.add(volume)
        findings.extend(_conflict_findings(conflict))
    blockers = [
        f for f in findings if f.startswith("recursive-policy-or-align-levels:")
    ]
    if record.get("feature_gate_enabled") and blockers:
        findings.append("gate-enabled-with-unresolved-conflicts")
    return sorted(findings)


def gate_may_be_enabled(record):
    return audit_selinuxmount_readiness(record) == []


def _good():
    return {
        "selinux_enforcing": True,
        "feature_gate_enabled": False,
        "warning_controller_enabled": True,
        "metric_name": CONFLICT_METRIC,
        "metric_value": 1,
        "conflicts": [
            {
                "volume": "data",
                "pods": ["a", "b"],
                "levels": ["s0:c1,c2", "s0:c3,c4"],
                "se_linux_change_policy": "Recursive",
            }
        ],
    }


def _self_check():
    assert audit_selinuxmount_readiness(_good()) == []
    bad = _good()
    bad["warning_controller_enabled"] = False
    bad["conflicts"] = [
        dict(_good()["conflicts"][0], se_linux_change_policy="MountOption")
    ]
    codes = audit_selinuxmount_readiness(bad)
    assert "warning-controller-not-enabled" in codes
    assert "recursive-policy-or-align-levels:data" in codes
    print("k8s_selinuxmount_audit self-check ok")


if __name__ == "__main__":
    _self_check()
