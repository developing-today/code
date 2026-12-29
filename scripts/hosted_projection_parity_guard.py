#!/usr/bin/env python3
"""Guard: hosted PM/Fleet projection parity (#9477).

The hosted editions implement the same read/action schemas as the local
projection with no semantic drift: schema versions match, read field sets
and action sets are identical, error codes agree, changes are additive,
and parity is proven by a conformance run against both editions — never
asserted from one side alone.
"""

import sys


def validate(rec):
    f = []
    if rec.get("local_schema_version") != rec.get("hosted_schema_version"):
        f.append("hosted/local schema versions differ")
    if set(rec.get("local_read_fields") or []) != set(
        rec.get("hosted_read_fields") or []
    ):
        f.append("read field sets drift between editions")
    if set(rec.get("local_actions") or []) != set(rec.get("hosted_actions") or []):
        f.append("action sets drift between editions")
    if set(rec.get("local_error_codes") or []) != set(
        rec.get("hosted_error_codes") or []
    ):
        f.append("error codes drift between editions")
    if not rec.get("additive_only"):
        f.append("projection change is not additive-only")
    if not rec.get("conformance_run_both_editions"):
        f.append("parity not proven by a conformance run on both editions")
    if rec.get("semantic_drift_waived_without_record"):
        f.append("semantic drift waived without a recorded decision")
    if not rec.get("local_read_fields") or not rec.get("local_actions"):
        f.append("projection surface empty/missing")
    return f


GOOD = {
    "local_schema_version": 3,
    "hosted_schema_version": 3,
    "local_read_fields": ["id", "state", "fence"],
    "hosted_read_fields": ["fence", "id", "state"],
    "local_actions": ["claim", "release", "complete"],
    "hosted_actions": ["complete", "claim", "release"],
    "local_error_codes": ["stale_fence", "ineligible"],
    "hosted_error_codes": ["ineligible", "stale_fence"],
    "additive_only": True,
    "conformance_run_both_editions": True,
    "semantic_drift_waived_without_record": False,
}

if __name__ == "__main__":
    assert validate(GOOD) == [], validate(GOOD)
    print("hosted_projection_parity_guard self-check OK")
