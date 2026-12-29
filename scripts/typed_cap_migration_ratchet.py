#!/usr/bin/env python3
"""Migration ratchet for stringly-typed capability sets (#26114).

Typed entry points (lane AS) and typed profile diffs (lane EP) landed,
but other id-caps modules still carry BTreeSet<String> capability sets.
This core compares a fresh inventory against a recorded baseline:
stringly modules may only shrink, a new stringly module is a finding
even if the total holds, capability names absent from the registry
(typos) are named per module, and a module claiming typed status
while still listing raw names is a contradiction. Pure stdlib; the
caller supplies the inventory.
"""

from __future__ import annotations


def check_migration(baseline, current, registry):
    """baseline/current: {module: {"typed": bool, "caps": [names]}}.
    registry: iterable of known capability names.
    Returns (findings, shrinks)."""
    findings, shrinks = [], []
    known = set(registry)
    if not known:
        return ["empty-registry"], []
    base_stringly = {m for m, r in baseline.items() if not r.get("typed")}
    cur_stringly = {m for m, r in current.items() if not r.get("typed")}
    for module in sorted(cur_stringly - base_stringly):
        findings.append(f"new-stringly-module:{module}")
    for module in sorted(base_stringly - cur_stringly):
        if module in current:
            shrinks.append(f"migrated-to-typed:{module}")
        else:
            shrinks.append(f"module-removed:{module}")
    if len(cur_stringly) > len(base_stringly):
        findings.append(
            f"stringly-total-grew:{len(base_stringly)}->{len(cur_stringly)}"
        )
    for module in sorted(current):
        row = current[module]
        caps = row.get("caps", [])
        if len(caps) != len(set(caps)):
            findings.append(f"duplicate-caps:{module}")
        for cap in sorted(set(caps) - known):
            findings.append(f"unknown-cap:{module}:{cap}")
        if row.get("typed") and row.get("raw_names"):
            findings.append(f"typed-but-raw-names:{module}")
    return sorted(findings), sorted(shrinks)


def _self_check():
    base = {
        "preflight": {"typed": True, "caps": ["net"]},
        "legacy": {"typed": False, "caps": ["net", "fs"]},
    }
    assert check_migration(base, base, ["net", "fs"]) == ([], [])
    cur = {
        "preflight": {"typed": True, "caps": ["net"]},
        "legacy": {"typed": True, "caps": ["net", "fs"]},
    }
    findings, shrinks = check_migration(base, cur, ["net", "fs"])
    assert findings == [] and shrinks == ["migrated-to-typed:legacy"]
    findings, _ = check_migration(base, base, ["net"])
    assert "unknown-cap:legacy:fs" in findings
    print("typed_cap_migration_ratchet self-check ok")


if __name__ == "__main__":
    _self_check()
