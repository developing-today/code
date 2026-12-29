#!/usr/bin/env python3
"""Guard for requirement-crosswalk census drift (#9198).

The crosswalk is pinned to a census: counts must reconcile, every
requirement maps to exactly one owner, unmapped or double-mapped rows
are named, and a census newer than the pin makes the crosswalk stale,
never silently current.
"""

from __future__ import annotations


def check_crosswalk(record: dict) -> list[str]:
    findings: list[str] = []
    rows = record.get("rows") or ()
    owners: dict[str, str] = {}
    for row in rows:
        req = row.get("requirement")
        owner = row.get("owner")
        if not owner:
            findings.append(f"requirement {req} is unmapped")
            continue
        if req in owners and owners[req] != owner:
            findings.append(f"requirement {req} double-mapped ({owners[req]}, {owner})")
        owners[req] = owner
    total = record.get("census_total")
    if total is None or total != len(owners):
        findings.append("crosswalk count does not reconcile with census total")
    if record.get("census_version") != record.get("pinned_census_version"):
        if not record.get("stale_named"):
            findings.append("census moved past the pin without naming staleness")
    if not record.get("generated_from"):
        findings.append("crosswalk generation source is unrecorded")
    return findings


def _good() -> dict:
    return {
        "rows": [
            {"requirement": "r1", "owner": "a"},
            {"requirement": "r2", "owner": "b"},
        ],
        "census_total": 2,
        "census_version": 7,
        "pinned_census_version": 7,
        "generated_from": "census-7",
    }


if __name__ == "__main__":
    assert check_crosswalk(_good()) == []
    print("crosswalk_census_drift_guard self-check OK")
