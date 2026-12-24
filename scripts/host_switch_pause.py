#!/usr/bin/env python3
"""Host-switch visible-pause core (developing-today/code#22829).

Switching a live flock between hosts must bound the visible pause:
prepare the destination off the critical path, switch only at an
acknowledged simulation-tick boundary under a single authoritative
owner, and keep the source active — with a stated reason — when the
target falls behind or exceeds the memory budget. Rapid double-switches
and interrupted transfers still apply every action exactly once. The
display-gap report judges p50/p95/max against one 33.3 ms interval and
names any population where that is not sustainable.
"""

from __future__ import annotations

import math
from dataclasses import dataclass, field

TARGET_GAP_MS = 33.3


@dataclass
class Switch:
    source: str
    destination: str
    population: int
    memory_budget_kib: int
    state: str = "preparing"  # preparing|ready|committed|aborted|kept-source
    reason: str | None = None
    _applied: set[str] = field(default_factory=set)

    def prepare(self, *, target_rss_kib: int, ticks_behind: int,
                max_ticks_behind: int = 2) -> str:
        """Off-critical-path preparation; refusal keeps the source active."""
        if self.state != "preparing":
            raise ValueError(f"cannot prepare from {self.state}")
        if target_rss_kib > self.memory_budget_kib:
            self.state = "kept-source"
            self.reason = (f"target RSS {target_rss_kib} KiB exceeds budget "
                           f"{self.memory_budget_kib} KiB")
        elif ticks_behind > max_ticks_behind:
            self.state = "kept-source"
            self.reason = f"target {ticks_behind} ticks behind at prepare time"
        else:
            self.state = "ready"
        return self.state

    def commit(self, *, owner: str, acknowledged_tick: int,
               current_tick: int) -> str:
        """Switch only at an acknowledged boundary, by the single owner."""
        if self.state != "ready":
            raise ValueError(f"cannot commit from {self.state}")
        if owner != self.source:
            raise ValueError("only the authoritative owner may commit a switch")
        if acknowledged_tick != current_tick:
            raise ValueError("switch must land on the acknowledged tick boundary")
        self.state = "committed"
        return self.destination

    def interrupt(self) -> None:
        """An interrupted transfer leaves the source authoritative."""
        if self.state == "committed":
            raise ValueError("a committed switch cannot be interrupted")
        self.state = "aborted"
        self.reason = "transfer interrupted; source remains authoritative"

    def apply_action(self, action_id: str) -> bool:
        """Exactly-once replay across the switch, however often delivered."""
        if action_id in self._applied:
            return False
        self._applied.add(action_id)
        return True


def percentile(samples_ms: list[float], pct: float) -> float:
    if not samples_ms:
        raise ValueError("no samples")
    ordered = sorted(samples_ms)
    rank = max(1, math.ceil(pct / 100 * len(ordered)))
    return ordered[rank - 1]


def gap_report(samples_by_population: dict[int, list[float]]) -> dict:
    """p50/p95/max display gap per population vs the 33.3 ms target."""
    report = {}
    for population, samples in sorted(samples_by_population.items()):
        p95 = percentile(samples, 95)
        report[population] = {
            "p50_ms": percentile(samples, 50),
            "p95_ms": p95,
            "max_ms": max(samples),
            "sustainable": p95 <= TARGET_GAP_MS,
        }
    return report


def _self_check() -> None:
    sw = Switch("packed", "hecs", population=1_000_000,
                memory_budget_kib=200_000)
    assert sw.prepare(target_rss_kib=84_890, ticks_behind=1) == "ready"
    assert sw.apply_action("key-1") and not sw.apply_action("key-1")
    assert sw.commit(owner="packed", acknowledged_tick=7,
                     current_tick=7) == "hecs"
    over = Switch("packed", "bevy", 1_000_000, memory_budget_kib=100_000)
    assert over.prepare(target_rss_kib=153_620, ticks_behind=0) == "kept-source"
    assert over.reason and "exceeds budget" in over.reason
    report = gap_report({10_000: [16.0, 17.0, 16.5],
                         1_000_000: [27.79, 53.11, 72.0]})
    assert report[10_000]["sustainable"] is True
    assert report[1_000_000]["sustainable"] is False
    print("host_switch_pause self-check ok")


if __name__ == "__main__":
    _self_check()
