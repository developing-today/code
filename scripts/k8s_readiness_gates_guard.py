#!/usr/bin/env python3
"""Kubernetes ReadinessGatesNotReady diagnostics (#27229).

A Pod can be ``ContainersReady: True`` yet ``Ready: False`` with
reason ``ReadinessGatesNotReady``: every container probe passes, but
a custom condition named in ``spec.readinessGates`` has not been
patched to True by its external controller (via the ``/status``
subresource).  The rollout stalls looking like an app failure.

Distinctions the runbook must make:

* gate condition **absent** -- the controller never patched it
  (not running, wrong selector, or no ``pods/status`` RBAC);
* gate condition **False** -- the controller evaluated and said no;
* gate condition **True but Ready False** -- a different condition
  is the blocker; blaming the gate sends debugging the wrong way;
* a gate type present in status but not declared in the spec --
  stale condition from a previous spec revision.
"""

from __future__ import annotations


class ReadinessGateError(ValueError):
    pass


def diagnose(pod):
    """Diagnose a parsed Pod dict. Returns a dict with ``findings``
    (codes), ``pending_gates`` and ``missing_gates``."""
    if not isinstance(pod, dict):
        raise ReadinessGateError("pod must be a dict")
    spec = pod.get("spec") or {}
    status = pod.get("status") or {}
    gates = [g.get("conditionType") for g in spec.get("readinessGates") or []]
    conditions = {c.get("type"): c for c in status.get("conditions") or []}
    findings = []
    pending, missing = [], []
    for gate in gates:
        cond = conditions.get(gate)
        if cond is None:
            missing.append(gate)
            findings.append("readiness-gate-condition-absent")
        elif cond.get("status") != "True":
            pending.append(gate)
            findings.append("readiness-gate-not-ready")
    for ctype in conditions:
        if ctype not in gates and ctype not in (
            "Ready",
            "ContainersReady",
            "Initialized",
            "PodScheduled",
            "PodReadyToStartContainers",
            "PodHasNetwork",
        ):
            findings.append("readiness-gate-stale-condition")
    ready = conditions.get("Ready") or {}
    containers = conditions.get("ContainersReady") or {}
    if containers.get("status") == "True" and ready.get("status") == "False":
        if ready.get("reason") == "ReadinessGatesNotReady":
            findings.append("rollout-blocked-by-readiness-gate")
            if not pending and not missing:
                findings.append("readiness-gate-reason-inconsistent")
        else:
            findings.append("rollout-blocked-not-by-gate")
    if ready.get("status") == "True" and (pending or missing):
        findings.append("ready-true-despite-pending-gate")
    return {
        "findings": list(dict.fromkeys(findings)),
        "pending_gates": pending,
        "missing_gates": missing,
        "gates": gates,
    }


def controller_rbac_ok(rules):
    """The gate controller needs update/patch on pods/status --
    plain pods write does not cover the status subresource."""
    for rule in rules or []:
        resources = rule.get("resources") or []
        verbs = rule.get("verbs") or []
        if "pods/status" in resources and (
            "update" in verbs or "patch" in verbs or "*" in verbs
        ):
            return True
    return False


def _self_check():
    pod = {
        "spec": {"readinessGates": [{"conditionType": "example.com/ready"}]},
        "status": {
            "conditions": [
                {"type": "ContainersReady", "status": "True"},
                {
                    "type": "Ready",
                    "status": "False",
                    "reason": "ReadinessGatesNotReady",
                },
            ]
        },
    }
    got = diagnose(pod)
    assert got["missing_gates"] == ["example.com/ready"], got
    assert "rollout-blocked-by-readiness-gate" in got["findings"]
    assert not controller_rbac_ok([{"resources": ["pods"], "verbs": ["update"]}])
    assert controller_rbac_ok([{"resources": ["pods/status"], "verbs": ["patch"]}])
    print("k8s_readiness_gates_guard self-check ok")


if __name__ == "__main__":
    _self_check()
