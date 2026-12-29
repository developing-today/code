#!/usr/bin/env python3
"""Credits-refusal retry guard (#16913).

When an upstream door refuses generation because the account balance
is too low, that refusal is terminal until the balance changes: it
must be classified apart from transient failures, retries must be
bounded (no retry storm against a drained account), the owner is
alerted once per refusal episode, a fallback route is considered
explicitly, and generation resumes only after a fresh balance check
shows headroom. Pure core; topping up stays with the umbrella.
"""

from __future__ import annotations
from dataclasses import dataclass

MAX_CREDITS_RETRIES = 1


@dataclass(frozen=True)
class Refusal:
    door: str
    classified_as: str = "credits"  # credits | transient | unknown
    retries_after_refusal: int = 0
    owner_alerts: int = 1
    fallback_considered: bool = True
    resumed: bool = False
    balance_rechecked_fresh: bool = False
    balance_headroom: bool = False


def validate(items) -> list:
    f = []
    for r in items:
        p = f"{r.door}:"
        if r.classified_as not in ("credits", "transient", "unknown"):
            f.append(f"{p} refusal classification must be credits/transient/unknown")
        if (
            r.classified_as == "credits"
            and r.retries_after_refusal > MAX_CREDITS_RETRIES
        ):
            f.append(
                f"{p} credits refusal is terminal until balance changes; "
                f"{r.retries_after_refusal} retries is a retry storm"
            )
        if (
            r.classified_as == "unknown"
            and r.retries_after_refusal > MAX_CREDITS_RETRIES
        ):
            f.append(f"{p} unclassified refusal must not be retried as transient")
        if r.owner_alerts == 0:
            f.append(f"{p} credits refusal must alert the owner")
        if r.owner_alerts > 1:
            f.append(
                f"{p} owner alerted {r.owner_alerts} times for one refusal episode; alert once"
            )
        if not r.fallback_considered:
            f.append(
                f"{p} fallback route must be considered explicitly, not silently skipped"
            )
        if r.resumed and not r.balance_rechecked_fresh:
            f.append(f"{p} resume requires a fresh balance recheck")
        if r.resumed and r.balance_rechecked_fresh and not r.balance_headroom:
            f.append(f"{p} resumed without balance headroom")
        if r.retries_after_refusal < 0 or r.owner_alerts < 0:
            f.append(f"{p} counts cannot be negative")
    return f


def _sound():
    return Refusal("antigravity-acp", "credits", 0, 1, True, True, True, True)


def _self_check():
    assert validate([_sound()]) == []
    assert validate([Refusal("antigravity-acp", "credits", 9, 0, False)])
    print("credits_refusal_retry_guard self-check OK")


if __name__ == "__main__":
    _self_check()
