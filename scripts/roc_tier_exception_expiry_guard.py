#!/usr/bin/env python3
"""Tier-exception expiry guard for Roc import policy (#26112).

Transitive tier imports are guarded (lane JM); the remaining hole is
the exception list itself. An exception that never expires, has no
owner or reason, covers everything with a wildcard, or no longer
matches any real import quietly becomes permanent policy. This core
names each of those, and a tier violation covered only by an invalid
exception is still a violation. Pure stdlib; caller supplies data.
"""

from __future__ import annotations

TIER_RANK = {"pure": 0, "capability": 1, "host": 2}


def _exception_problems(exc, now_day):
    problems = []
    if exc.get("import") == "*" or exc.get("scope") == "*":
        problems.append("overbroad")
    if not exc.get("owner"):
        problems.append("missing-owner")
    if not exc.get("reason"):
        problems.append("missing-reason")
    expires = exc.get("expires_day")
    if not isinstance(expires, int):
        problems.append("missing-expiry")
    elif expires < now_day:
        problems.append("expired")
    return problems


def check_exceptions(packages, exceptions, now_day):
    """packages: {name: {tier, imports: [{name, tier}]}}.
    exceptions: [{package, import, owner, reason, expires_day}].
    Returns sorted findings."""
    findings = []
    valid = set()
    seen = set()
    violations = set()
    for name in sorted(packages):
        row = packages[name]
        rank = TIER_RANK.get(row.get("tier"))
        if rank is None:
            findings.append(f"unknown-tier:{name}:{row.get('tier')}")
            continue
        for imp in row.get("imports", []):
            irank = TIER_RANK.get(imp.get("tier"))
            if irank is None:
                findings.append(f"unknown-tier:{imp.get('name')}:{imp.get('tier')}")
            elif irank > rank:
                violations.add((name, imp.get("name")))
    for exc in exceptions:
        key = (exc.get("package"), exc.get("import"))
        label = f"{key[0]}:{key[1]}"
        if key in seen:
            findings.append(f"duplicate-exception:{label}")
        seen.add(key)
        problems = _exception_problems(exc, now_day)
        for problem in problems:
            findings.append(f"{problem}-exception:{label}")
        if not problems:
            valid.add(key)
        if key not in violations:
            findings.append(f"unused-exception:{label}")
    for pkg, imp in sorted(violations):
        if (pkg, imp) not in valid:
            findings.append(f"tier-violation:{pkg}:{imp}")
    return sorted(findings)


def _self_check():
    pkgs = {"cards": {"tier": "pure", "imports": [{"name": "net", "tier": "host"}]}}
    exc = [
        {
            "package": "cards",
            "import": "net",
            "owner": "felix",
            "reason": "bridge",
            "expires_day": 200,
        }
    ]
    assert check_exceptions(pkgs, exc, 100) == []
    assert "expired-exception:cards:net" in check_exceptions(pkgs, exc, 300)
    assert "tier-violation:cards:net" in check_exceptions(pkgs, [], 100)
    print("roc_tier_exception_expiry_guard self-check ok")


if __name__ == "__main__":
    _self_check()
