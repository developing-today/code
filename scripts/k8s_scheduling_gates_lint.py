#!/usr/bin/env python3
"""Kubernetes spec.schedulingGates lint (#25645).

A gated pod sits in scheduler_pending_pods{queue="gated"} until every
gate in spec.schedulingGates is removed.  Gate names are qualified
names: a DNS-subdomain prefix (the owning controller's domain), a
slash, and a name segment.  Gates are set at creation and only ever
removed afterwards -- a controller that re-adds a gate (or adds one
post-creation) fights the scheduler and can wedge the pod.  Alerting
must keep queue="gated" distinct from genuinely unschedulable pods.
"""

from __future__ import annotations

import re

_PREFIX = re.compile(r"^[a-z0-9]([-a-z0-9.]*[a-z0-9])?$")
_NAME = re.compile(r"^[A-Za-z0-9]([-A-Za-z0-9_.]*[A-Za-z0-9])?$")
MAX_PREFIX = 253
MAX_NAME = 63


class LintError(ValueError):
    pass


def validate_gate_name(name: str) -> str:
    """A scheduling gate name must be domain-qualified:
    '<dns-subdomain>/<name>'.  Returns the name or raises LintError."""
    if not isinstance(name, str) or name.count("/") != 1:
        raise LintError(
            f"scheduling gate {name!r} is not domain-qualified "
            "(expected '<domain>/<name>')"
        )
    prefix, _, segment = name.partition("/")
    if len(prefix) > MAX_PREFIX or not _PREFIX.match(prefix) or "." not in prefix:
        raise LintError(
            f"scheduling gate prefix {prefix!r} is not a DNS "
            "subdomain with at least one dot"
        )
    if len(segment) > MAX_NAME or not _NAME.match(segment):
        raise LintError(
            f"scheduling gate name segment {segment!r} is not a "
            "valid qualified-name segment (<=63 chars)"
        )
    return name


def audit_pod(spec: dict) -> list[str]:
    """Findings for one pod spec's schedulingGates."""
    findings = []
    gates = spec.get("schedulingGates") or []
    names = []
    for gate in gates:
        name = gate.get("name") if isinstance(gate, dict) else None
        if not name:
            findings.append("schedulingGates entry without a name")
            continue
        names.append(name)
        try:
            validate_gate_name(name)
        except LintError as exc:
            findings.append(str(exc))
    dupes = sorted({n for n in names if names.count(n) > 1})
    for name in dupes:
        findings.append(f"duplicate scheduling gate {name!r}")
    return findings


def audit_gate_mutation(old_gates: list, new_gates: list) -> list[str]:
    """Post-creation, gates may only be removed.  Any added (or
    re-added) gate name is a finding."""
    old = {g.get("name") for g in old_gates if isinstance(g, dict)}
    new = {g.get("name") for g in new_gates if isinstance(g, dict)}
    return [
        f"scheduling gate {name!r} added after pod creation; "
        "gates are creation-time only and may only be removed"
        for name in sorted(new - old)
    ]


def audit_alert(expr: str) -> list[str]:
    """A pending-pods alert must not page on gated pods as if they
    were unschedulable: either it selects a queue other than gated,
    or it explicitly excludes queue=\"gated\"."""
    if "scheduler_pending_pods" not in expr:
        return []
    if 'queue="gated"' in expr and "!=" not in expr:
        return []
    if 'queue!="gated"' in expr or "queue=~" in expr:
        return []
    if 'queue="' in expr:
        return []
    return [
        "scheduler_pending_pods alert does not distinguish "
        'queue="gated" from unschedulable pods'
    ]


def _self_check() -> None:
    assert validate_gate_name("example.com/hold-for-quota")
    for bad in ("hold", "example/hold", "example.com/", "/hold"):
        try:
            validate_gate_name(bad)
        except LintError:
            pass
        else:
            raise AssertionError(bad)
    assert audit_pod({"schedulingGates": [{"name": "a.example/x"}]}) == []
    assert audit_gate_mutation([{"name": "a.example/x"}], []) == []
    assert audit_gate_mutation([], [{"name": "a.example/x"}])
    assert audit_alert('scheduler_pending_pods{queue!="gated"} > 0') == []
    assert audit_alert("scheduler_pending_pods > 0")
    print("k8s_scheduling_gates_lint self-check ok")


if __name__ == "__main__":
    _self_check()
