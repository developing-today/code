#!/usr/bin/env python3
"""Guard for #9475: dependencies/activity/outcomes view receipt (lane PO bounded slice).

Validates a declarative record; umbrella stays open for live wiring.
"""

import json, sys

RULES = [
    ("blocker_graph_present", "blocker graph must be present and acyclic"),
    ("source_cursor_recorded", "every view fact carries its source cursor"),
    ("view_receipt_explicit", "view receipt is explicit, never inferred from fetch"),
    ("recently_changed_bounded", "recently-changed window is bounded and named"),
    (
        "outcome_distinct_from_activity",
        "outcome views are distinct from activity views",
    ),
    ("stale_cursor_named", "a stale cursor is named, not presented as fresh"),
    ("dependency_direction_declared", "dependency edge direction is declared"),
    ("partial_view_not_complete", "a partial view is never presented as complete"),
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
        print("SELF-CHECK-PASS dependency_activity_view_receipt_guard")
        sys.exit(0)
    rec = json.load(sys.stdin)
    errs = validate(rec)
    print(json.dumps({"ok": not errs, "errors": errs}))
    sys.exit(0 if not errs else 1)
