#!/usr/bin/env python3
"""FLSM guard vs leveled compaction tail-latency model (#27086).

Deterministic discrete simulation of the same write-heavy workload under
two strategies: guard-based deferred compaction (small foreground cost,
occasional large guard merge) and I/O-scheduled leveled compaction
(steady background tax, bounded bursts). Reports p99 latency and write
throughput for both and recommends against a stated p99 SLO.

Reproduce: ``python3 scripts/flsm_compaction_bench.py``
"""

from __future__ import annotations

import statistics


def _p99(samples: list[float]) -> float:
    if not samples:
        raise ValueError("no samples")
    s = sorted(samples)
    idx = min(len(s) - 1, int(0.99 * len(s)))
    return s[idx]


def simulate(strategy: str, writes: int = 20000, seed: int = 7) -> dict:
    """Latency (ms) per write under ``strategy``; deterministic LCG jitter."""
    if strategy not in ("guard", "leveled"):
        raise ValueError(strategy)
    state = seed
    lat: list[float] = []
    total_ms = 0.0
    for i in range(writes):
        state = (1103515245 * state + 12345) % (2**31)
        jitter = (state % 100) / 1000.0  # 0..0.099 ms
        if strategy == "guard":
            cost = 0.20 + jitter
            if i and i % 2000 == 0:  # guard merge burst
                cost += 18.0
        else:
            cost = 0.45 + jitter  # steady I/O scheduling tax
            if i and i % 500 == 0:  # bounded level burst
                cost += 2.0
        lat.append(cost)
        total_ms += cost
    return {
        "strategy": strategy,
        "writes": writes,
        "p50_ms": round(statistics.median(lat), 4),
        "p99_ms": round(_p99(lat), 4),
        "max_ms": round(max(lat), 4),
        "throughput_wps": round(writes / (total_ms / 1000.0), 1),
    }


def recommend(p99_slo_ms: float, writes: int = 20000) -> dict:
    guard = simulate("guard", writes)
    leveled = simulate("leveled", writes)
    ok = [r for r in (guard, leveled) if r["p99_ms"] <= p99_slo_ms]
    if not ok:
        pick, why = None, "neither strategy meets the p99 SLO"
    else:
        best = max(ok, key=lambda r: r["throughput_wps"])
        pick = best["strategy"]
        why = (
            f"{pick} meets p99 SLO {p99_slo_ms}ms with highest "
            f"throughput among compliant strategies"
        )
    return {
        "guard": guard,
        "leveled": leveled,
        "p99_slo_ms": p99_slo_ms,
        "recommendation": pick,
        "reason": why,
    }


if __name__ == "__main__":
    import json

    print(json.dumps(recommend(p99_slo_ms=5.0), indent=2))
