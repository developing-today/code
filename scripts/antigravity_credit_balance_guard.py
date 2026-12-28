#!/usr/bin/env python3
"""Antigravity credit-balance guard (#16913).

The ACP door refused generation only at call time because the AI
credits balance was too low. A preflight balance check must name
the account, carry a fresh reading, warn before the floor is hit,
and never attempt generation below the floor. Live wiring stays
with the umbrella.
"""

from __future__ import annotations
from dataclasses import dataclass

MAX_READING_AGE_HOURS = 24.0
WARN_MULTIPLE = 2.0


@dataclass(frozen=True)
class CreditBalance:
    account: str
    balance: float = 100.0
    floor: float = 10.0
    reading_age_hours: float = 1.0
    warned: bool = False
    generation_attempted: bool = False
    topup_owner: str = "drewry"
    reported_healthy: bool = True


def validate(items) -> list:
    f = []
    seen = set()
    for r in items:
        p = f"{r.account}:"
        if not r.account:
            f.append("credit balance record names no account")
        if r.account in seen:
            f.append(f"{p} duplicate balance record for account")
        seen.add(r.account)
        if r.floor <= 0:
            f.append(f"{p} credit floor must be positive")
        if r.balance < 0:
            f.append(f"{p} credit balance cannot be negative")
        if r.reading_age_hours < 0 or r.reading_age_hours > MAX_READING_AGE_HOURS:
            f.append(
                f"{p} balance reading {r.reading_age_hours}h old, outside 0..{MAX_READING_AGE_HOURS}h bound"
            )
        if r.balance < r.floor * WARN_MULTIPLE and not r.warned:
            f.append(
                f"{p} balance {r.balance} within {WARN_MULTIPLE}x of floor {r.floor} without a low-balance warning"
            )
        if r.balance < r.floor and r.generation_attempted:
            f.append(f"{p} generation attempted below credit floor {r.floor}")
        if r.balance < r.floor and not r.topup_owner:
            f.append(f"{p} balance below floor with no top-up owner named")
        if r.balance < r.floor and r.reported_healthy:
            f.append(f"{p} reported healthy while balance is below floor")
    return f


def _self_check():
    assert validate([CreditBalance("antigravity")]) == []
    assert validate(
        [
            CreditBalance(
                "antigravity",
                balance=5.0,
                warned=True,
                generation_attempted=True,
                reported_healthy=False,
            )
        ]
    )
    print("antigravity_credit_balance_guard self-check OK")


if __name__ == "__main__":
    _self_check()
