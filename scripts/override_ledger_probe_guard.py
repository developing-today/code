#!/usr/bin/env python3
"""Override-ledger probe/closure policy core (#18342, U4).

Bounded slice: after a NixOS switch, each open Home Manager override entry
is re-probed. An entry closes only when its probe passes AND the flake now
expresses the fix; a failing or stale probe keeps the entry open and named;
an override unrectified after three rebuild cycles escalates (decided on
the issue). Live wiring stays open.
"""
from __future__ import annotations

import sys

MAX_PROBE_AGE_SECONDS = 86_400
ESCALATE_AFTER_CYCLES = 3


def _bad_int(v) -> bool:
    return not isinstance(v, int) or isinstance(v, bool)


def validate_probe_outcome(entry: dict) -> list[str]:
    findings: list[str] = []
    for field in ("changed", "host", "reason", "issue"):
        if not entry.get(field):
            findings.append(f"override entry missing {field}")
    if not entry.get("probe_declared"):
        findings.append("override entry needs a probe proving it is live")
    age = entry.get("probe_age_seconds")
    if _bad_int(age) or age < 0:
        findings.append("probe_age_seconds must be a non-negative integer")
    elif age > MAX_PROBE_AGE_SECONDS and entry.get("closed"):
        findings.append("entry closed on a stale probe (>1d) refused")
    if entry.get("closed") and not entry.get("probe_passed"):
        findings.append("entry closed without a passing probe")
    if entry.get("closed") and not entry.get("flake_expresses_fix"):
        findings.append("entry closed before the flake expresses the fix")
    if entry.get("switch_proceeded_despite_divergence"):
        findings.append("switch must hold/report when it would remove a live fix")
    cycles = entry.get("unrectified_cycles")
    if _bad_int(cycles) or cycles < 0:
        findings.append("unrectified_cycles must be a non-negative integer")
    elif cycles >= ESCALATE_AFTER_CYCLES and not entry.get("escalated"):
        findings.append("override unrectified after 3 cycles must escalate")
    return findings


def _self_check() -> int:
    entry = {"changed": "unit foo", "host": "amd-6", "reason": "hotfix",
             "issue": "#18342", "probe_declared": True,
             "probe_age_seconds": 60, "probe_passed": True,
             "flake_expresses_fix": True, "closed": True,
             "unrectified_cycles": 0}
    assert validate_probe_outcome(entry) == []
    assert validate_probe_outcome(dict(entry, probe_passed=False))
    assert validate_probe_outcome(dict(entry, closed=False,
                                        unrectified_cycles=3))
    print("override_ledger_probe_guard self-check OK")
    return 0


if __name__ == "__main__":
    sys.exit(_self_check())
