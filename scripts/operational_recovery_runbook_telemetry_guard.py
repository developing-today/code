#!/usr/bin/env python3
"""Guard for #9490: operational recovery runbook telemetry (lane PO bounded slice).

Validates a declarative record; umbrella stays open for live wiring.
"""

import json, sys

RULES = [
    (
        "unknown_state_inspectable",
        "unknown/conflict/stuck operations are operator-inspectable",
    ),
    (
        "safe_reconcile_procedure",
        "reconcile procedure is safe and uses existing surfaces",
    ),
    ("reauthorize_explicit", "re-authorization is explicit, never implicit on retry"),
    ("telemetry_emitted", "recovery actions emit telemetry with operation id"),
    ("runbook_linked", "the runbook is linked from the inspection surface"),
    ("stuck_age_bound", "stuck operations escalate past a named age bound"),
    ("no_silent_discard", "recovery never silently discards an operation"),
    (
        "checkpoint_expiry_recovery",
        "checkpoint/expiry enables interrupted-session recovery",
    ),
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
        print("SELF-CHECK-PASS operational_recovery_runbook_telemetry_guard")
        sys.exit(0)
    rec = json.load(sys.stdin)
    errs = validate(rec)
    print(json.dumps({"ok": not errs, "errors": errs}))
    sys.exit(0 if not errs else 1)
