#!/usr/bin/env python3
"""Churn-bounded rebalance simulator (Google Slicer model, issue #25933).

Models Slicer's two-phase approach: hot slices are split *before* any
movement, then assignment changes are made under a per-round churn
budget (default 9% of total load moved) so rebalancing never stampedes
the fleet.  Also compares against a consistent-hashing baseline under
skewed key loads: key movement fraction and tail-load ratio
(max server load / mean server load).
"""
from __future__ import annotations

import hashlib
from dataclasses import dataclass, replace

DEFAULT_CHURN_BUDGET = 0.09


@dataclass(frozen=True)
class Slice:
    name: str
    load: float
    server: str

    def __post_init__(self):
        if not self.name or not self.server:
            raise ValueError("slice name and server are required")
        if self.load < 0:
            raise ValueError("slice load must be non-negative")


def split_hot_slices(slices, max_slice_load):
    """Phase 1: split any slice above max_slice_load into equal parts.

    Splitting happens in place (same server); movement is phase 2.
    Returns (new_slices, split_count).  A slice exactly at the cap is
    not split.  Parts are named name#i and preserve total load.
    """
    if max_slice_load <= 0:
        raise ValueError("max_slice_load must be positive")
    out, splits = [], 0
    for s in slices:
        if s.load <= max_slice_load:
            out.append(s)
            continue
        parts = int(-(-s.load // max_slice_load))  # ceil
        each = s.load / parts
        for i in range(parts):
            out.append(replace(s, name=f"{s.name}#{i}", load=each))
        splits += 1
    return out, splits


def server_loads(slices):
    loads = {}
    for s in slices:
        loads[s.server] = loads.get(s.server, 0.0) + s.load
    return loads


def tail_load_ratio(slices):
    loads = server_loads(slices)
    if not loads:
        return 1.0
    mean = sum(loads.values()) / len(loads)
    return max(loads.values()) / mean if mean else 1.0


def plan_round(slices, servers, churn_budget=DEFAULT_CHURN_BUDGET,
               max_slice_load=None):
    """Phase 2: move slices from overloaded to underloaded servers.

    Greedy: repeatedly take the largest slice on the hottest server and
    move it to the coldest server if that reduces the max load and the
    moved-load fraction stays within churn_budget.  Returns
    (new_slices, moved_load, total_load).  Movement never exceeds the
    budget; leftover imbalance is reported via tail_load_ratio, not
    forced through.
    """
    if not 0 < churn_budget <= 1:
        raise ValueError("churn_budget must be in (0, 1]")
    if not servers:
        raise ValueError("at least one server is required")
    work = list(slices)
    if max_slice_load is not None:
        work, _ = split_hot_slices(work, max_slice_load)
    total = sum(s.load for s in work)
    if total == 0:
        return work, 0.0, 0.0
    budget = churn_budget * total
    moved = 0.0
    while True:
        loads = {srv: 0.0 for srv in servers}
        for s in work:
            loads[s.server] = loads.get(s.server, 0.0) + s.load
        hot = max(loads, key=loads.get)
        cold = min(loads, key=loads.get)
        if hot == cold or loads[hot] <= loads[cold]:
            break
        candidates = sorted((s for s in work if s.server == hot),
                            key=lambda s: -s.load)
        progressed = False
        for cand in candidates:
            if moved + cand.load > budget:
                continue
            # Only move if it does not make the cold server the new max
            # beyond the current hot load.
            if loads[cold] + cand.load >= loads[hot]:
                continue
            work = [replace(s, server=cold) if s is cand else s
                    for s in work]
            moved += cand.load
            progressed = True
            break
        if not progressed:
            break
    return work, moved, total


def _ring_point(text):
    return int.from_bytes(hashlib.sha256(text.encode()).digest()[:8], "big")


def consistent_hash_assignment(key_loads, servers, vnodes=64):
    """Baseline: assign each key to the next vnode clockwise."""
    if not servers:
        raise ValueError("at least one server is required")
    ring = sorted((_ring_point(f"{srv}#{i}"), srv)
                  for srv in servers for i in range(vnodes))
    out = []
    for key, load in key_loads.items():
        point = _ring_point(key)
        owner = next((srv for p, srv in ring if p >= point), ring[0][1])
        out.append(Slice(key, float(load), owner))
    return out


def compare(key_loads, servers, churn_budget=DEFAULT_CHURN_BUDGET):
    """Compare Slicer-style rebalancing vs consistent hashing."""
    baseline = consistent_hash_assignment(key_loads, servers)
    mean = sum(key_loads.values()) / len(servers) if servers else 0
    rebalanced, moved, total = plan_round(
        baseline, servers, churn_budget,
        max_slice_load=mean / 2 if mean else None)
    return {
        "baseline_tail_ratio": tail_load_ratio(baseline),
        "slicer_tail_ratio": tail_load_ratio(rebalanced),
        "moved_fraction": moved / total if total else 0.0,
        "churn_budget": churn_budget,
    }


def _self_check():
    slices = [Slice("hot", 90.0, "a"), Slice("cold", 10.0, "b")]
    split, n = split_hot_slices(slices, 30.0)
    assert n == 1 and abs(sum(s.load for s in split) - 100.0) < 1e-9
    result = compare({f"k{i}": 10.0 for i in range(20)}, ["a", "b", "c"])
    assert result["moved_fraction"] <= DEFAULT_CHURN_BUDGET + 1e-9
    print("slicer_rebalance_sim self-check ok", result)


if __name__ == "__main__":
    _self_check()
