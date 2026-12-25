#!/usr/bin/env python3
"""Guard slice for developing-today/code#25898: six-plane deployed-thing census registry.

Bounded, offline validation of a record describing the live state;
the umbrella stays open for live wiring. Exit 1 with findings named.
"""

import copy, json, sys

PLANES = {"turso", "laptop", "cloudflare", "porkbun", "github", "google-cloud"}
CLASSES = {"controlled", "uncontrolled", "unknown"}


def validate(r):
    f = []
    planes = set(r.get("planes_verified") or [])
    for p in sorted(PLANES - planes):
        f.append(f"plane unverified: {p}")
    seen = set()
    for e in r.get("entries") or []:
        i = e.get("id")
        if not i:
            f.append("entry missing id")
            continue
        if i in seen:
            f.append(f"duplicate entry: {i}")
        seen.add(i)
        if e.get("plane") not in PLANES:
            f.append(f"{i}: unknown plane")
        c = e.get("classification")
        if c not in CLASSES:
            f.append(f"{i}: unclassified")
        if c == "unknown" and not (e.get("owner") and e.get("next_step")):
            f.append(f"{i}: unknown without owner/next_step")
        if c == "controlled" and not e.get("iac_source"):
            f.append(f"{i}: controlled without IaC source")
        if c == "uncontrolled" and e.get("counted_as_controlled"):
            f.append(f"{i}: uncontrolled counted as controlled")
    if not r.get("registry_path"):
        f.append("registry not landed (no path)")
    if not r.get("census_at"):
        f.append("census timestamp missing")
    return f


GOOD = {
    "planes_verified": sorted(PLANES),
    "registry_path": "registry/deployed.json",
    "census_at": "2026-12-24T00:00:00Z",
    "entries": [
        {
            "id": "w1",
            "plane": "cloudflare",
            "classification": "controlled",
            "iac_source": "tofu/w1",
        },
        {
            "id": "x1",
            "plane": "turso",
            "classification": "unknown",
            "owner": "felix",
            "next_step": "verify",
        },
    ],
}


def main(argv):
    if not argv or "--self-check" in argv:
        bad = validate({})
        good = validate(copy.deepcopy(GOOD))
        print(json.dumps({"good_findings": good, "empty_findings": len(bad)}))
        return 0 if not good and bad else 1
    rec = json.load(sys.stdin)
    findings = validate(rec)
    for x in findings:
        print(x)
    return 1 if findings else 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
