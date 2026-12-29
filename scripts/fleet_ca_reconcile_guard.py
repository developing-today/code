#!/usr/bin/env python3
"""Fleet-CA reconciliation engine guard (#9159).

Three-way merge against the last verified baseline: per-field
conflicts preserved (never timestamp-wins), absence from an API
failure or permission change never counts as deletion, verified
removals become dated zz.delete tombstones mirrored in both stores
(never physical deletion), the event journal is append-only with no
secret plaintext in indices, and production runs only after backup +
reviewed plan + approval.
"""

import sys


def check(plan):
    findings = []
    if not plan.get("baseline_verified"):
        findings.append("no last-verified common baseline")
    if plan.get("conflict_policy") != "preserve":
        findings.append("conflicts not preserved (timestamp-wins refused)")
    if plan.get("absence_is_deletion"):
        findings.append("absence counts as deletion (API failure would delete)")
    for r in plan.get("removals") or []:
        if not r.get("verified"):
            findings.append(f"unverified removal: {r.get('id')}")
        if not str(r.get("tombstone", "")).startswith("zz.delete"):
            findings.append(f"removal without zz.delete tombstone: {r.get('id')}")
        if r.get("mirrored") is not True:
            findings.append(f"tombstone not mirrored in both stores: {r.get('id')}")
        if r.get("physical_delete"):
            findings.append(f"physical deletion refused: {r.get('id')}")
    if plan.get("journal_append_only") is not True:
        findings.append("event journal not append-only")
    if plan.get("secret_plaintext_in_index"):
        findings.append("secret plaintext in journal indices")
    if plan.get("production") and not (
        plan.get("backup_done") and plan.get("plan_reviewed") and plan.get("approved")
    ):
        findings.append("production run without backup+reviewed plan+approval")
    return findings


def _self_check():
    good = {
        "baseline_verified": True,
        "conflict_policy": "preserve",
        "removals": [
            {
                "id": "a",
                "verified": True,
                "tombstone": "zz.delete.2026-12-24",
                "mirrored": True,
            }
        ],
        "journal_append_only": True,
        "production": True,
        "backup_done": True,
        "plan_reviewed": True,
        "approved": True,
    }
    assert check(good) == [], check(good)
    assert check(dict(good, absence_is_deletion=True)) != []
    print("fleet_ca_reconcile_guard self-check ok")


if __name__ == "__main__":
    _self_check()
    sys.exit(0)
