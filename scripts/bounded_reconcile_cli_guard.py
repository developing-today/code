#!/usr/bin/env python3
"""Guard: bounded refresh/watch/reconcile CLI + capability contract (#9510)."""

import sys


def validate(rec):
    f = []
    if not rec.get("capability"):
        f.append("capability not declared")
    for field, bound in (
        ("page_size", 500),
        ("watch_seconds", 86400),
        ("max_items", 100000),
    ):
        v = rec.get(field)
        if not isinstance(v, int) or v <= 0:
            f.append(f"{field} missing/unbounded")
        elif v > bound:
            f.append(f"{field} over bound {bound}")
    interval = rec.get("watch_interval_seconds")
    if rec.get("mode") == "watch" and (
        not isinstance(interval, (int, float)) or interval < 5
    ):
        f.append("watch interval missing or busy-loop (<5s)")
    if rec.get("mutates") and not rec.get("apply_explicit"):
        f.append("reconcile mutates without explicit apply")
    if rec.get("mutates") and rec.get("capability") == "read-only":
        f.append("read-only capability mutates")
    if rec.get("partial") and rec.get("reported_complete"):
        f.append("partial reconcile reported complete")
    if rec.get("resumed") and not rec.get("cursor"):
        f.append("resume without cursor")
    if rec.get("rate_per_minute") is None:
        f.append("rate bound not declared")
    return f


GOOD = {
    "capability": "reconcile",
    "page_size": 100,
    "watch_seconds": 3600,
    "max_items": 10000,
    "mode": "watch",
    "watch_interval_seconds": 30,
    "mutates": True,
    "apply_explicit": True,
    "partial": False,
    "reported_complete": True,
    "resumed": True,
    "cursor": "c1",
    "rate_per_minute": 600,
}

if __name__ == "__main__":
    assert validate(GOOD) == [], validate(GOOD)
    print("bounded_reconcile_cli_guard self-check OK")
