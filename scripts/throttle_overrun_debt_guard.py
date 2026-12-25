#!/usr/bin/env python3
"""Content-creation throttle overrun-debt guard (#2227, lane OE slice).

Pure record validator: validate(record) returns named findings; empty = pass.
Overrun in one window carries as debt into the next; debt is capped, resets
never forgive silently, and ledgers stay isolated.
Umbrella stays open for live wiring.
"""

import sys


def validate(record):
    f = []
    if not isinstance(record, dict):
        return ["record-not-object"]
    budget = record.get("window_budget")
    spent = record.get("window_spent")
    debt_in = record.get("debt_carried_in")
    debt_out = record.get("debt_carried_out")
    for name, val in (
        ("window_budget", budget),
        ("window_spent", spent),
        ("debt_carried_in", debt_in),
        ("debt_carried_out", debt_out),
    ):
        if not isinstance(val, (int, float)) or isinstance(val, bool) or val < 0:
            f.append(name.replace("_", "-") + "-missing-or-negative")
    if all(
        isinstance(v, (int, float)) and not isinstance(v, bool)
        for v in (budget, spent, debt_in, debt_out)
    ):
        overrun = max(0, spent + debt_in - budget)
        if debt_out < overrun:
            f.append("overrun-not-fully-carried")
    cap = record.get("debt_cap")
    if not isinstance(cap, (int, float)) or isinstance(cap, bool) or cap <= 0:
        f.append("debt-cap-missing")
    elif (
        isinstance(debt_out, (int, float))
        and debt_out > cap
        and record.get("over_cap_action")
        not in ("hard-stop", "escalate", "hard-stop-and-escalate")
    ):
        f.append("debt-over-cap-no-action")
    if record.get("reset_forgives_debt"):
        f.append("reset-forgives-debt-silently")
    if record.get("ledger_isolation") not in ("per-ledger", "per-ledger-and-actor"):
        f.append("ledger-isolation-undeclared")
    if not record.get("window_id"):
        f.append("window-id-missing")
    return f


GOOD = {
    "window_budget": 100,
    "window_spent": 80,
    "debt_carried_in": 10,
    "debt_carried_out": 0,
    "debt_cap": 50,
    "over_cap_action": "hard-stop-and-escalate",
    "reset_forgives_debt": False,
    "ledger_isolation": "per-ledger",
    "window_id": "2026-W52",
}


def main():
    findings = validate(GOOD)
    if findings:
        print("FAIL", findings)
        return 1
    print("throttle_overrun_debt_guard self-check OK")
    return 0


if __name__ == "__main__":
    sys.exit(main())
