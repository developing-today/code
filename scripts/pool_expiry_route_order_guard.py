#!/usr/bin/env python3
"""Pool expiry route-order guard (#18656).

Measured resets showed chains trying later-expiring plans first.
Core rules: within a chain (main and every fallback pass) plans are
ordered by measured expiry, the protected OpenAI reserve staying
last is a policy note not an actionable finding, unknown expiry is
named not silently ordered, and a plan appears once per chain.
Pure core; live route wiring stays with the umbrella.
"""

from __future__ import annotations
from dataclasses import dataclass


@dataclass(frozen=True)
class RouteChain:
    chain: str
    plans: tuple = ()  # plan names in try order
    expiry_hours: tuple = ()  # parallel measured hours-to-reset, -1 unknown
    protected_reserve: str = ""  # plan allowed last despite earlier expiry
    reserve_noted: bool = False


def validate(items) -> list:
    f = []
    for c in items:
        if len(c.plans) != len(c.expiry_hours):
            f.append(f"{c.chain}: plans/expiry length mismatch")
            continue
        if len(set(c.plans)) != len(c.plans):
            f.append(f"{c.chain}: duplicate plan in chain")
        for p, h in zip(c.plans, c.expiry_hours):
            if h < 0:
                f.append(
                    f"{c.chain}: {p} expiry unknown, must be named not silently ordered"
                )
        for i in range(len(c.plans) - 1):
            a, b = c.plans[i], c.plans[i + 1]
            ha, hb = c.expiry_hours[i], c.expiry_hours[i + 1]
            if ha < 0 or hb < 0:
                continue
            if b == c.protected_reserve and hb < ha:
                if not c.reserve_noted:
                    f.append(
                        f"{c.chain}: protected reserve {b} last must be reported as policy note"
                    )
                continue
            if hb < ha:
                f.append(f"{c.chain}: {b} expires before {a} but is tried after it")
    return f


def _sound():
    return RouteChain("scout", ("deepseek", "beam", "sol"), (4, 8, 2), "sol", True)


def _self_check():
    assert validate([_sound()]) == []
    assert validate([RouteChain("x", ("a", "b"), (8, 4))])
    print("pool_expiry_route_order_guard self-check OK")


if __name__ == "__main__":
    _self_check()
