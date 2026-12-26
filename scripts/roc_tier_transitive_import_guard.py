#!/usr/bin/env python3
"""Guard for #26112: transitive capability-tier import closure.

Direct-edge and cycle checks live in roc_tier_import_guard; this guard
checks the transitive closure: a pure-tier package must not reach an
effectful-tier package through any chain of intermediates, every
package's tier must be known, and self-imports are named.
"""

import sys

TIERS = {"pure", "capability", "effectful"}


def _closure(name, imports):
    seen, stack = set(), list(imports.get(name) or [])
    while stack:
        nxt = stack.pop()
        if nxt in seen:
            continue
        seen.add(nxt)
        stack.extend(imports.get(nxt) or [])
    return seen


def validate(record):
    findings = []
    packages = record.get("packages") or {}
    if not packages:
        findings.append("no packages recorded")
    imports = {name: (info.get("imports") or []) for name, info in packages.items()}
    for name, info in packages.items():
        tier = info.get("tier")
        if tier not in TIERS:
            findings.append(f"{name}: tier {tier or 'missing'} is unknown")
        if name in imports[name]:
            findings.append(f"{name}: imports itself")
        for dep in imports[name]:
            if dep not in packages:
                findings.append(f"{name}: imports unrecorded package {dep}")
        if tier == "pure":
            for reached in sorted(_closure(name, imports)):
                if packages.get(reached, {}).get("tier") == "effectful":
                    findings.append(
                        f"{name}: pure package transitively reaches effectful {reached}"
                    )
    return findings


def _good():
    return {
        "packages": {
            "roc-deck": {"tier": "pure", "imports": ["roc-rng"]},
            "roc-rng": {"tier": "pure", "imports": []},
            "id-shell": {"tier": "effectful", "imports": ["roc-deck"]},
        }
    }


def main():
    assert validate(_good()) == []
    bad = _good()
    bad["packages"]["roc-rng"]["imports"] = ["id-shell"]
    assert validate(bad), "transitive effectful reach must be flagged"
    print("roc_tier_transitive_import_guard self-check OK")
    return 0


if __name__ == "__main__":
    sys.exit(main())
