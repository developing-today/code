#!/usr/bin/env python3
"""Hub-level fair guest scheduler policy core (#15577).

Bounded, fair CPU service for runnable worlds: each world key
gets a scheduling quantum of fuel per round, service is
work-conserving (idle quantum redistributes), and no world —
including a continuously respawning spinner — may take more
than its fair share while others are runnable.  Victim latency
is judged by the oracle rule from the issue: at least five
repetitions, median victim p99 at or under 1.10x the
equivalent-work baseline.  Pure decision core; Tokio wiring
stays with the umbrella.
"""
from __future__ import annotations

from dataclasses import dataclass, field
from statistics import median

VICTIM_P99_TARGET = 1.10
MIN_REPETITIONS = 5


@dataclass
class Scheduler:
    quantum: int                       # fuel per world per round
    attained: dict = field(default_factory=dict)   # world -> fuel served
    runnable: set = field(default_factory=set)

    def admit(self, world: str) -> None:
        self.runnable.add(world)
        self.attained.setdefault(world, 0)

    def retire(self, world: str) -> None:
        self.runnable.discard(world)

    def next_world(self) -> str | None:
        """Least-attained runnable world; ties break by name so
        the order is deterministic and starvation-free."""
        if not self.runnable:
            return None
        return min(self.runnable, key=lambda w: (self.attained[w], w))

    def serve(self, world: str, fuel: int) -> int:
        """Serve up to one quantum; returns fuel actually served.
        A spinner asking for more is cut at the quantum so the
        next round rebalances."""
        if world not in self.runnable:
            raise ValueError(f"world not runnable: {world}")
        if fuel <= 0:
            raise ValueError("fuel must be positive")
        served = min(fuel, self.quantum)
        self.attained[world] += served
        return served

    def fair_share_bound(self, rounds: int) -> int:
        """Max fuel any world may attain over `rounds` rounds
        while at least one other world is runnable."""
        return rounds * self.quantum


def starvation_check(sched: Scheduler, served_counts: dict) -> list:
    findings = []
    for world in sorted(sched.runnable):
        if served_counts.get(world, 0) == 0:
            findings.append(f"runnable world never served: {world}")
    return findings


def oracle_verdict(victim_p99_ratios) -> tuple:
    """(passed, reason): >=5 repetitions, median ratio <= 1.10."""
    ratios = list(victim_p99_ratios)
    if len(ratios) < MIN_REPETITIONS:
        return False, f"need >={MIN_REPETITIONS} repetitions, got {len(ratios)}"
    med = median(ratios)
    if med > VICTIM_P99_TARGET:
        return False, f"median victim p99 {med:.3f}x above {VICTIM_P99_TARGET}x target"
    return True, f"median victim p99 {med:.3f}x within target"


def _self_check() -> None:
    s = Scheduler(quantum=100)
    s.admit("spinner"); s.admit("victim")
    order = []
    for _ in range(4):
        w = s.next_world()
        order.append(w)
        assert s.serve(w, 10_000) == 100  # cut at quantum
    assert order.count("victim") == 2 and order.count("spinner") == 2
    assert oracle_verdict([1.288])[0] is False       # one rep: no verdict
    assert oracle_verdict([1.02, 1.05, 1.01, 1.09, 1.03])[0] is True
    assert oracle_verdict([27.859] * 5)[0] is False  # respawn spinner profile
    print("fair_guest_scheduler_policy self-check ok")


if __name__ == "__main__":
    _self_check()
