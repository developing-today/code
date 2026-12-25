#!/usr/bin/env python3
"""Spanner-style bounded-uncertainty commit-wait modeling (#26479).

Spec-template model parameterizing TrueTime clock error bound (epsilon),
commit-wait latency overlap, and replica ``t_safe`` read-only bounds:

* TrueTime ``TT.now()`` returns an interval ``[earliest, latest]`` of width
  ``2*epsilon`` guaranteed to contain real time.
* A commit timestamp ``s`` is chosen as ``latest``; commit-wait then holds
  the acknowledgement until ``TT.now().earliest > s``, which takes at most
  ``2*epsilon`` -- and that wait overlaps replication, so it is not purely
  additive latency when replication takes longer.
* External consistency follows: if transaction T2 starts after T1's commit
  acknowledgement, then ``s2 > s1``.
* A read-only transaction at timestamp ``ts`` can be served by a replica
  once ``ts <= t_safe`` (the replica's safe time); the group's readable
  bound is the minimum ``t_safe`` across replicas.
* Bounded-staleness reads pick ``earliest - staleness_bound`` so they never
  read from the future relative to the client's bound.

Refs #21513; source supplement
research-supplement-spanner-osdi12-truetime-21513-b236-v1.
"""

from __future__ import annotations

import json
from dataclasses import dataclass


@dataclass(frozen=True)
class TrueTimeInterval:
    earliest: float
    latest: float

    @property
    def width(self) -> float:
        return self.latest - self.earliest


def tt_now(now: float, epsilon: float) -> TrueTimeInterval:
    if epsilon < 0:
        raise ValueError("epsilon must be non-negative")
    return TrueTimeInterval(earliest=now - epsilon, latest=now + epsilon)


def commit_timestamp(now: float, epsilon: float) -> float:
    """s = TT.now().latest, the standard Spanner choice."""
    return tt_now(now, epsilon).latest


def commit_wait_seconds(epsilon: float, replication_seconds: float = 0.0) -> float:
    """Worst-case added wait: 2*epsilon, overlapped with replication."""
    if epsilon < 0 or replication_seconds < 0:
        raise ValueError("epsilon and replication time must be non-negative")
    return max(0.0, 2.0 * epsilon - replication_seconds)


def externally_consistent(
    s1: float, t1_ack_real_time: float, t2_start_real_time: float, s2: float
) -> bool:
    """If T2 starts after T1 acked, external consistency needs s2 > s1."""
    if t2_start_real_time <= t1_ack_real_time:
        return True  # no ordering obligation
    return s2 > s1


def group_t_safe(replica_safe_times: list[float]) -> float:
    if not replica_safe_times:
        raise ValueError("at least one replica is required")
    return min(replica_safe_times)


def can_serve_read(read_ts: float, replica_safe_time: float) -> bool:
    return read_ts <= replica_safe_time


def bounded_staleness_timestamp(
    now: float, epsilon: float, staleness_bound: float
) -> float:
    if staleness_bound < 0:
        raise ValueError("staleness bound must be non-negative")
    return tt_now(now, epsilon).earliest - staleness_bound


def main() -> int:
    epsilon = 0.007  # 7 ms, the figure from the Spanner paper
    print(
        json.dumps(
            {
                "epsilon_seconds": epsilon,
                "commit_wait_worst_seconds": commit_wait_seconds(epsilon),
                "interval_width_seconds": tt_now(100.0, epsilon).width,
            },
            indent=2,
        )
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
