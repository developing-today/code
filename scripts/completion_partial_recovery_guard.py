#!/usr/bin/env python3
"""#9517 completion state machine — partial/recovery angle (lane MO, 2026-12-24)."""

STATES = ("prepared", "partial", "recovering", "complete", "rolled_back")


def validate(r):
    f = []
    if r.get("state") not in STATES:
        f.append("unknown completion state")
    if r.get("state") == "partial" and r.get("reported_complete"):
        f.append("partial must never be reported complete")
    if r.get("state") == "complete" and not r.get("verified"):
        f.append("complete needs direct verification")
    if r.get("state") == "prepared" and r.get("prepared_age_s", 0) > r.get(
        "prepared_bound_s", 3600
    ):
        f.append("stale prepared state must expire or recover")
    if r.get("state") == "recovering" and not r.get("idempotency_key"):
        f.append("recovery needs an idempotency key")
    if r.get("recovery_repeats_effect"):
        f.append("recovery must not repeat external effects")
    if r.get("state") == "rolled_back" and not r.get("rollback_reason"):
        f.append("rollback needs a named reason")
    if not r.get("operation_id"):
        f.append("missing stable operation id")
    if r.get("ambiguous_outcome") and r.get("assumed_success"):
        f.append("ambiguous outcome never assumed success")
    return f


GOOD = dict(
    state="partial", reported_complete=False, operation_id="op-9", idempotency_key="k-9"
)


def main():
    assert validate(dict(GOOD)) == [], validate(dict(GOOD))
    print("SELF-CHECK-PASS")


if __name__ == "__main__":
    main()
