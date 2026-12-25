#!/usr/bin/env python3
"""Parked-revalidation single-flight guard (#16006).

Condition-aware parked tasks are revalidated by a periodic sweep.
Two sweepers racing the same parked task can double-release it, and
a lease that never expires strands it. This pure core names those
states: at most one live revalidation lease per task, leases are
bounded, release happens only under the lease holder, a satisfied
condition is rechecked inside the lease (not from a stale snapshot),
and an expired lease is reclaimable rather than silently dropped.
Live activation stays with the umbrella.
"""

from __future__ import annotations
from dataclasses import dataclass

MAX_LEASE_SECONDS = 900


@dataclass(frozen=True)
class Revalidation:
    task: str
    live_leases: int = 1
    lease_seconds: int = 300
    released_by_lease_holder: bool = True
    condition_rechecked_in_lease: bool = True
    expired_lease_reclaimable: bool = True
    released: bool = True
    condition_satisfied: bool = True


def validate(items) -> list:
    f = []
    for r in items:
        p = f"{r.task}:"
        if r.live_leases < 0:
            f.append(f"{p} live lease count cannot be negative")
        if r.live_leases > 1:
            f.append(
                f"{p} {r.live_leases} live revalidation leases; single-flight violated, double-release possible"
            )
        if r.lease_seconds <= 0:
            f.append(f"{p} lease must have a positive bound")
        if r.lease_seconds > MAX_LEASE_SECONDS:
            f.append(
                f"{p} lease {r.lease_seconds}s exceeds {MAX_LEASE_SECONDS}s bound; a dead sweeper would strand the task"
            )
        if r.released and not r.released_by_lease_holder:
            f.append(f"{p} released by a non-lease-holder")
        if r.released and not r.condition_rechecked_in_lease:
            f.append(
                f"{p} release decided from a stale snapshot; recheck the condition inside the lease"
            )
        if r.released and not r.condition_satisfied:
            f.append(f"{p} released while its park condition is unsatisfied")
        if not r.expired_lease_reclaimable:
            f.append(
                f"{p} expired lease is not reclaimable; task strands until manual repair"
            )
    return f


def _sound():
    return Revalidation("task-1")


def _self_check():
    assert validate([_sound()]) == []
    assert validate(
        [
            Revalidation(
                "task-1",
                live_leases=2,
                lease_seconds=99999,
                released_by_lease_holder=False,
            )
        ]
    )
    print("parked_revalidation_singleflight_guard self-check OK")


if __name__ == "__main__":
    _self_check()
