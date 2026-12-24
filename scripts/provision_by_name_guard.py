#!/usr/bin/env python3
"""Provision-by-name guard for fleet-command tiers (code#16368).

T2 (laptop-agent token file) and T3 (proxy env) must be provisioned
inside the job BY NAME — never as dispatch-command arguments, which are
visible in run metadata/logs. A tier whose named secret is absent is a
named provisioning finding, not a silent 0/5.
"""

from __future__ import annotations

import re

TIERS = {
    "T2": {"secret": "LAPTOP_AGENT_TOKEN", "materialize": "token-file"},
    "T3": {"secret": "FLEET_PROXY_ENV", "materialize": "env"},
}
_SECRET_REF = re.compile(r"\$\{\{\s*secrets\.([A-Za-z0-9_]+)\s*\}\}")


def audit_dispatch(command, env_refs):
    """command: dispatch string; env_refs: {NAME: '${{ secrets.X }}'}."""
    findings = []
    if _SECRET_REF.search(command or ""):
        findings.append(
            "secret referenced in dispatch command (visible in run metadata)"
        )
    for tier, spec in TIERS.items():
        ref = (env_refs or {}).get(spec["secret"], "")
        m = _SECRET_REF.fullmatch(ref.strip()) if isinstance(ref, str) else None
        if not m:
            findings.append(f"{tier}: {spec['secret']} not provisioned by name")
        elif m.group(1) != spec["secret"]:
            findings.append(f"{tier}: provisioned from wrong secret {m.group(1)}")
    return findings


def tier_verdict(tier, provisioned, warm_ok, warm_total):
    if tier not in TIERS:
        return {"verdict": "refuse", "reason": "unknown tier"}
    if not provisioned:
        return {
            "verdict": "provisioning-finding",
            "reason": f"{tier} secret {TIERS[tier]['secret']} absent in job",
        }
    if warm_total <= 0:
        return {"verdict": "refuse", "reason": "no warm calls attempted"}
    return {
        "verdict": "pass" if warm_ok == warm_total else "fail",
        "reason": f"{warm_ok}/{warm_total} warm calls",
    }


def _self_check():
    good = {s["secret"]: "${{ secrets." + s["secret"] + " }}" for s in TIERS.values()}
    assert audit_dispatch("fleet http health", good) == []
    assert audit_dispatch("fleet http health --token ${{ secrets.X }}", good)
    print("provision_by_name_guard self-check ok")


if __name__ == "__main__":
    _self_check()
