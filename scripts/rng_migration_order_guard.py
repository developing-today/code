#!/usr/bin/env python3
"""Private-RNG migration order guard (code#26099).

The audit counted 49 production private-RNG hits and the ratchet
keeps them from growing; the migrations themselves still need an
order. An app is ready to migrate only with golden vectors pinning
its current seeded behaviour and a declared seed-compatibility story
for the shared package. Ready apps order by hit count descending,
then name; blocked apps are named with their reason; an app claiming
migration while hits remain is a finding.
"""

import json
import sys


def evaluate(apps):
    findings = []
    ready = []
    blocked = {}
    seen = set()
    for app in apps:
        name = app.get("name", "")
        if not name:
            findings.append("unnamed app record")
            continue
        if name in seen:
            findings.append(f"{name}: duplicate migration record")
            continue
        seen.add(name)
        hits = app.get("hits")
        if not isinstance(hits, int) or hits < 0:
            findings.append(f"{name}: hit count missing or negative")
            continue
        if app.get("migrated"):
            if hits:
                findings.append(f"{name}: migrated but {hits} private-RNG hits remain")
            continue
        if hits == 0:
            findings.append(f"{name}: zero hits but not marked migrated")
            continue
        reasons = []
        if not app.get("golden_vectors"):
            reasons.append("no golden vectors")
        if not app.get("seed_compatible"):
            reasons.append("seed compatibility undeclared")
        if reasons:
            blocked[name] = reasons
        else:
            ready.append((name, hits))
    ready.sort(key=lambda item: (-item[1], item[0]))
    return {
        "findings": findings,
        "order": [name for name, _ in ready],
        "blocked": blocked,
    }


def _self_check():
    apps = [
        {"name": "b", "hits": 2, "golden_vectors": True, "seed_compatible": True},
        {"name": "a", "hits": 5, "golden_vectors": True, "seed_compatible": True},
    ]
    assert evaluate(apps)["order"] == ["a", "b"]
    print("rng_migration_order_guard self-check ok")


if __name__ == "__main__":
    if "--self-check" in sys.argv:
        _self_check()
    else:
        print(json.dumps(evaluate(json.load(sys.stdin))))
