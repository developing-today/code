#!/usr/bin/env python3
"""Zanzibar zookie causal-consistency & lock-tuple guard (#25379).

Relation-tuple ACL checks that carry a zookie must evaluate at a
snapshot at least as new as the zookie (snapshot_ts >= zookie_ts);
evaluating an allow on an older snapshot reopens the "new enemy"
race, where a revocation (A1) the zookie already covers is invisible
to a stale replica while a later content write (A2) is visible.
Optimistic lock-tuple CAS must retry cleanly on conflict, with a
bounded retry budget, and never commit over a version it did not
observe.
"""

import sys


def _is_ts(v):
    return isinstance(v, (int, float)) and not isinstance(v, bool) and v >= 0


def audit(checks):
    findings = []
    if not checks:
        return ["checks: none supplied, zookie coverage unverified"]
    for i, c in enumerate(checks):
        if not isinstance(c, dict):
            findings.append(f"check[{i}]: not a mapping")
            continue
        name = c.get("name") or f"check[{i}]"
        decision = c.get("decision")
        if decision not in ("allow", "deny"):
            findings.append(f"{name}: decision={decision!r} not allow/deny")
        snap, zookie = c.get("snapshot_ts"), c.get("zookie_ts")
        if zookie is not None and not _is_ts(zookie):
            findings.append(f"{name}: zookie_ts={zookie!r} not a valid timestamp")
            zookie = None
        if snap is not None and not _is_ts(snap):
            findings.append(f"{name}: snapshot_ts={snap!r} not a valid timestamp")
            snap = None
        if zookie is not None and snap is None:
            findings.append(
                f"{name}: zookie supplied but snapshot_ts missing, "
                "causal consistency unverified"
            )
        elif zookie is not None and snap < zookie and decision == "allow":
            findings.append(
                f"{name}: allow at snapshot_ts={snap} < zookie_ts={zookie} "
                "(new-enemy race: revocation covered by the zookie may be "
                "invisible to this replica)"
            )
        lock = c.get("lock_tuple")
        if lock is not None:
            if not isinstance(lock, dict):
                findings.append(f"{name}: lock_tuple not a mapping")
                continue
            outcome = lock.get("outcome")
            retries, budget = lock.get("retries", 0), lock.get("max_retries")
            if outcome not in ("committed", "conflict", "aborted"):
                findings.append(f"{name}: lock outcome={outcome!r} unknown")
            if budget is None:
                findings.append(
                    f"{name}: lock-tuple CAS without a bounded max_retries budget"
                )
            elif not isinstance(budget, int) or budget < 0:
                findings.append(
                    f"{name}: max_retries={budget!r} not a non-negative integer"
                )
            elif isinstance(retries, int) and retries > budget:
                findings.append(
                    f"{name}: lock retries {retries} exceed budget {budget}"
                )
            if outcome == "conflict" and lock.get("committed_anyway"):
                findings.append(
                    f"{name}: lock-tuple conflict committed "
                    "anyway without a clean CAS retry"
                )
            if (
                outcome == "committed"
                and lock.get("conflicted_first")
                and not (isinstance(retries, int) and retries >= 1)
            ):
                findings.append(
                    f"{name}: committed after lock conflict with no recorded retry"
                )
            exp, act = lock.get("expected_version"), lock.get("actual_version")
            if (
                outcome == "committed"
                and exp is not None
                and act is not None
                and act != exp
                and not lock.get("conflicted_first")
            ):
                findings.append(
                    f"{name}: committed over lock version {act} while "
                    f"expecting {exp} with no conflict recorded"
                )
    return findings


def _self_check():
    good = [
        {
            "name": "doc-read",
            "decision": "allow",
            "snapshot_ts": 120,
            "zookie_ts": 100,
            "lock_tuple": {
                "outcome": "committed",
                "retries": 1,
                "max_retries": 3,
                "conflicted_first": True,
                "expected_version": 7,
                "actual_version": 7,
            },
        }
    ]
    assert audit(good) == [], audit(good)
    stale = [dict(good[0], snapshot_ts=90)]
    assert any("new-enemy" in f for f in audit(stale)), audit(stale)
    print("zanzibar_zookie_guard self-check ok")


if __name__ == "__main__":
    _self_check()
    sys.exit(0)
