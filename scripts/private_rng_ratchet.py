#!/usr/bin/env python3
"""Migration ratchet for the private-RNG inventory (#26099).

Lane GA classified the audit hits: 49 production (named 8, LCG 24,
splitmix 17), 0 test-context, 102 shared-RNG imports. Counting alone
does not stop the inventory growing back. This core compares a fresh
audit against a recorded baseline: production hits per kind may only
shrink (or hold), a new app appearing in the inventory is a finding
even if the total holds, and test-context hits never count against
the ratchet. Shrinks are reported so the baseline can be tightened.
Pure stdlib; the caller supplies audit counts.
"""

from __future__ import annotations

KINDS = ("named_xorshift", "private_lcg", "private_splitmix")


def check_ratchet(baseline, current):
    """baseline/current: {kind: {app: production_hits}} plus optional
    'test_context_hits' int in current. Returns (findings, shrinks)."""
    findings, shrinks = [], []
    for kind in sorted(set(baseline) | set(current)):
        if kind == "test_context_hits":
            continue
        if kind not in KINDS:
            findings.append(f"unknown-kind:{kind}")
            continue
        base_apps = baseline.get(kind, {})
        cur_apps = current.get(kind, {})
        for app in sorted(set(cur_apps) - set(base_apps)):
            if cur_apps[app] > 0:
                findings.append(f"new-app:{kind}:{app}")
        for app in sorted(set(base_apps) & set(cur_apps)):
            if cur_apps[app] > base_apps[app]:
                findings.append(
                    f"grew:{kind}:{app}:{base_apps[app]}->{cur_apps[app]}")
            elif cur_apps[app] < base_apps[app]:
                shrinks.append(
                    f"shrank:{kind}:{app}:{base_apps[app]}->{cur_apps[app]}")
        for app in sorted(set(base_apps) - set(cur_apps)):
            if base_apps[app] > 0:
                shrinks.append(f"migrated:{kind}:{app}:{base_apps[app]}->0")
        base_total = sum(base_apps.values())
        cur_total = sum(cur_apps.values())
        if cur_total > base_total:
            findings.append(f"total-grew:{kind}:{base_total}->{cur_total}")
    return sorted(findings), sorted(shrinks)


def _self_check():
    base = {"private_lcg": {"chess": 2}, "private_splitmix": {"dice": 1}}
    assert check_ratchet(base, base) == ([], [])
    findings, shrinks = check_ratchet(
        base, {"private_lcg": {"chess": 1}, "test_context_hits": 5})
    assert findings == [] and len(shrinks) == 2
    findings, _ = check_ratchet(base, {"private_lcg": {"chess": 2, "go": 1}})
    assert "new-app:private_lcg:go" in findings
    print("private_rng_ratchet self-check ok")


if __name__ == "__main__":
    _self_check()
