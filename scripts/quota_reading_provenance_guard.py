#!/usr/bin/env python3
"""Quota reading provenance guard (#12200).

A quota reading is only as good as its provenance: every reading
carries its source and age, a stale reading is never presented as
fresh, a fallback source is named as fallback (never silently
substituted for the primary producer), and an unknown-age reading
cannot drive a stand-down or a resume decision. Pure core; fixing
the producer stays with the umbrella.
"""

from __future__ import annotations
from dataclasses import dataclass

MAX_FRESH_AGE_SECONDS = 900


@dataclass(frozen=True)
class Reading:
    pool: str
    source: str = "producer"  # producer | fallback | unknown
    age_seconds: float | None = 60.0
    presented_as_fresh: bool = True
    fallback_named: bool = False
    drives_decision: bool = False  # stand-down / resume / dispatch gate


def validate(items) -> list:
    f = []
    for r in items:
        p = f"{r.pool}:"
        if r.source not in ("producer", "fallback", "unknown"):
            f.append(f"{p} reading source must be producer/fallback/unknown")
        if r.age_seconds is not None and r.age_seconds < 0:
            f.append(f"{p} reading age cannot be negative")
        if r.presented_as_fresh and r.age_seconds is None:
            f.append(f"{p} unknown-age reading presented as fresh")
        if (
            r.presented_as_fresh
            and r.age_seconds is not None
            and r.age_seconds > MAX_FRESH_AGE_SECONDS
        ):
            f.append(f"{p} stale reading ({r.age_seconds:.0f}s) presented as fresh")
        if r.source == "fallback" and not r.fallback_named:
            f.append(f"{p} fallback source substituted silently; name it as fallback")
        if r.source == "unknown" and r.drives_decision:
            f.append(f"{p} unknown-source reading cannot drive a decision")
        if r.age_seconds is None and r.drives_decision:
            f.append(f"{p} unknown-age reading cannot drive a decision")
        if (
            r.drives_decision
            and r.age_seconds is not None
            and r.age_seconds > MAX_FRESH_AGE_SECONDS
        ):
            f.append(f"{p} stale reading cannot drive a decision")
    return f


def _sound():
    return Reading("weekly", "producer", 60.0, True, False, True)


def _self_check():
    assert validate([_sound()]) == []
    assert validate([Reading("weekly", "fallback", None, True, False, True)])
    print("quota_reading_provenance_guard self-check OK")


if __name__ == "__main__":
    _self_check()
