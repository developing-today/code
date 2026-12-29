#!/usr/bin/env python3
"""Guard core for #16840: conductor cycle ledger honesty.

Conductor sessions launch on cadence and complete their sweep, but
with no enrolled identity every cycle withholds dispatch, so the queue
is never claimed from and the silence heartbeat eventually fires. The
earlier slice judged identity resolution; this core judges the cycle
ledger: repeated withheld cycles must escalate instead of repeating,
queue state recorded as unknown must not be read as empty, claimable
work sitting through withheld cycles is named, and gaps in the cycle
log beyond cadence are named rather than read as quiet health.
"""

from __future__ import annotations


def evaluate(cycles, cadence_s=1200, max_withheld=3):
    findings = []
    ordered = sorted(cycles, key=lambda c: c.get("started_at", 0))
    withheld_streak = 0
    for prev, cur in zip(ordered, ordered[1:]):
        gap = cur.get("started_at", 0) - prev.get("started_at", 0)
        if gap > 2 * cadence_s:
            findings.append({"code": "cycle-log-gap", "gap_s": gap})
    for cycle in ordered:
        withheld = cycle.get("dispatch") == "withheld"
        if withheld:
            withheld_streak += 1
            if cycle.get("queue_state") == "empty":
                findings.append({"code": "withheld-recorded-as-empty-queue"})
            if (cycle.get("claimable_depth") or 0) > 0:
                findings.append(
                    {
                        "code": "claimable-work-withheld",
                        "depth": cycle.get("claimable_depth"),
                    }
                )
        else:
            withheld_streak = 0
        if cycle.get("claims", 0) and withheld:
            findings.append({"code": "claims-despite-withheld-dispatch"})
    if withheld_streak > max_withheld:
        findings.append(
            {"code": "withheld-streak-unbounded", "streak": withheld_streak}
        )
    if (
        ordered
        and all(c.get("dispatch") == "withheld" for c in ordered)
        and not any(c.get("escalated") for c in ordered)
    ):
        findings.append({"code": "withheld-never-escalated"})
    return findings


def _self_check():
    good = [
        {
            "started_at": 0,
            "dispatch": "dispatched",
            "claims": 2,
            "queue_state": "known",
            "claimable_depth": 5,
        },
        {
            "started_at": 1200,
            "dispatch": "dispatched",
            "claims": 1,
            "queue_state": "known",
            "claimable_depth": 3,
        },
    ]
    assert evaluate(good) == []
    stuck = [
        {
            "started_at": i * 1200,
            "dispatch": "withheld",
            "claims": 0,
            "queue_state": "unknown",
            "claimable_depth": 4,
        }
        for i in range(5)
    ]
    codes = {f["code"] for f in evaluate(stuck)}
    assert codes == {
        "claimable-work-withheld",
        "withheld-streak-unbounded",
        "withheld-never-escalated",
    }, codes
    print("conductor_cycle_ledger_guard self-check PASS")


if __name__ == "__main__":
    _self_check()
