#!/usr/bin/env python3
"""Tenant/policy-epoch threading guard for atlas-search bounded cache (#20637).

Live REST/MCP callers must pass a resolved tenant and the policy epoch the
request was authorized at; otherwise traffic falls to the legacy indefinite
cache path. This core decides, per request and per caller census, whether
the bounded path may serve and when the legacy path must refuse.
"""

from __future__ import annotations

SURFACES = ("rest", "mcp")


def authorize(surface, tenant, authorized_epoch, current_epoch):
    """Return (decision, findings). decision: bounded|refuse."""
    findings = []
    if surface not in SURFACES:
        findings.append(f"unknown surface {surface!r}: not a live search caller")
    if not tenant or not str(tenant).strip():
        findings.append("missing tenant: bounded cache requires a resolved tenant")
    if authorized_epoch is None:
        findings.append("missing authorized_epoch: epoch authority not consulted")
    elif not isinstance(authorized_epoch, int) or isinstance(authorized_epoch, bool):
        findings.append("authorized_epoch must be an integer epoch")
    elif authorized_epoch < current_epoch:
        findings.append(
            f"stale authorized_epoch {authorized_epoch} < current {current_epoch}: "
            "re-authorize before serving from bounded cache"
        )
    elif authorized_epoch > current_epoch:
        findings.append(
            f"future authorized_epoch {authorized_epoch} > current {current_epoch}: "
            "epoch authority disagreement, refuse"
        )
    if findings:
        return "refuse", findings
    return "bounded", []


def cache_policy_meta(decision):
    """meta.cache_policy is only advertised on the bounded path."""
    return "bounded" if decision == "bounded" else None


def audit_callers(callers):
    """callers: dicts name/threads_tenant/threads_epoch/uses_legacy."""
    findings = []
    names = {c.get("name") for c in callers}
    for surface in SURFACES:
        if surface not in names:
            findings.append(f"caller census missing live surface {surface}")
    for c in callers:
        name = c.get("name", "?")
        if not c.get("threads_tenant"):
            findings.append(f"{name} does not thread tenant into executeSearch")
        if not c.get("threads_epoch"):
            findings.append(
                f"{name} does not thread authorizedEpoch into executeSearch"
            )
        if c.get("uses_legacy"):
            findings.append(f"{name} still reaches the legacy indefinite cache path")
    return findings


def legacy_path_decision(callers):
    """Retire/refuse legacy only once every live caller threads both fields."""
    live = [c for c in callers if c.get("name") in SURFACES]
    if len(live) < len(SURFACES):
        return "keep", ["caller census incomplete: cannot retire legacy path"]
    if all(c.get("threads_tenant") and c.get("threads_epoch") for c in live):
        return "refuse", []
    return "keep", ["a live caller does not thread tenant+epoch yet"]


def _self_check():
    assert authorize("rest", "t1", 7, 7) == ("bounded", [])
    assert authorize("mcp", None, 7, 7)[0] == "refuse"
    assert authorize("rest", "t1", 6, 7)[0] == "refuse"
    ok = [
        {"name": s, "threads_tenant": True, "threads_epoch": True, "uses_legacy": False}
        for s in SURFACES
    ]
    assert audit_callers(ok) == []
    assert legacy_path_decision(ok) == ("refuse", [])
    print("atlas_cache_tenant_epoch_guard self-check ok")


if __name__ == "__main__":
    _self_check()
