#!/usr/bin/env python3
"""Guard: typed claim revalidation before mutation (#9492).

A claim taken from a selection snapshot must be revalidated, with a typed
result, against current state before any mutation: the atomic claim is a
compare-and-swap on the expected version, eligibility (not blocked/parked,
dependencies satisfied) is rechecked, the fence strictly increases, and a
failed revalidation leaves no partial mutation. Ownership, execution and
GitHub state stay distinct identifiers.
"""

import sys

INELIGIBLE = {"blocked", "parked", "done", "cancelled"}


def validate(rec):
    f = []
    if rec.get("revalidation") != "typed":
        f.append("claim revalidation result is not typed")
    if not rec.get("atomic_cas"):
        f.append("claim is not an atomic compare-and-swap")
    if rec.get("expected_version") != rec.get("current_version"):
        f.append("claim version mismatch not refused")
    if not rec.get("eligibility_rechecked"):
        f.append("eligibility not rechecked at claim time")
    if str(rec.get("state", "")).lower() in INELIGIBLE and rec.get("claimed"):
        f.append("ineligible item claimed")
    if rec.get("claimed") and not (rec.get("fence", 0) > rec.get("previous_fence", 0)):
        f.append("claim fence did not strictly increase")
    ids = [rec.get("owner_id"), rec.get("execution_id"), rec.get("github_ref")]
    if any(i is None for i in ids) or len(set(map(str, ids))) != 3:
        f.append("ownership/execution/GitHub identifiers conflated or missing")
    if rec.get("partial_mutation_on_failure"):
        f.append("failed revalidation left a partial mutation")
    if rec.get("claimed") and not rec.get("dependencies_satisfied"):
        f.append("claimed with unsatisfied dependencies")
    return f


GOOD = {
    "revalidation": "typed",
    "atomic_cas": True,
    "expected_version": 7,
    "current_version": 7,
    "eligibility_rechecked": True,
    "state": "ready",
    "claimed": True,
    "fence": 8,
    "previous_fence": 7,
    "owner_id": "felix",
    "execution_id": "sess-1",
    "github_ref": "code#9492",
    "partial_mutation_on_failure": False,
    "dependencies_satisfied": True,
}

if __name__ == "__main__":
    assert validate(GOOD) == [], validate(GOOD)
    print("typed_claim_revalidation_guard self-check OK")
