#!/usr/bin/env python3
"""Guard for #9476: desired/observed reconciliation freshness rollback (lane PO bounded slice).

Validates a declarative record; umbrella stays open for live wiring.
"""

import json, sys

RULES = [
    ("desired_observed_separate", "desired and observed state are recorded separately"),
    ("readback_receipt_required", "reconciliation requires a readback receipt"),
    ("drift_named_not_silenced", "drift is named, never silently overwritten"),
    ("stale_read_not_fresh", "a stale or partial read is never presented as fresh"),
    (
        "rollback_control_named",
        "rollback control and target are named before reconcile",
    ),
    ("conflict_state_distinct", "conflicted is distinct from blocked and pending"),
    (
        "verified_complete_evidence",
        "verified-complete requires evidence, not acceptance",
    ),
    ("pending_sync_visible", "pending external sync stays visible until verified"),
]


def validate(record):
    errors = []
    if not isinstance(record, dict):
        return ["record must be an object"]
    for key, desc in RULES:
        if record.get(key) is not True:
            errors.append(f"{key}: {desc}")
    return errors


def self_check():
    good = {k: True for k, _ in RULES}
    assert validate(good) == []
    for k, _ in RULES:
        bad = dict(good)
        bad[k] = False
        assert any(e.startswith(k) for e in validate(bad)), k
    return True


if __name__ == "__main__":
    if "--check" not in sys.argv:
        self_check()
        print("SELF-CHECK-PASS desired_observed_reconcile_freshness_guard")
        sys.exit(0)
    rec = json.load(sys.stdin)
    errs = validate(rec)
    print(json.dumps({"ok": not errs, "errors": errs}))
    sys.exit(0 if not errs else 1)
