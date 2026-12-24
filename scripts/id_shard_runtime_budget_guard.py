#!/usr/bin/env python3
"""id shard runtime-budget guard (#29822).

Sharding only helps if shards finish together inside the job budget:
every shard reports its runtime, the slowest shard stays under the
per-shard budget with headroom to the job timeout, and shard runtimes
stay balanced so one straggler cannot dominate the tier.
"""
from __future__ import annotations

import sys


def validate_shards(shards: list, budget_seconds: int = 1800,
                    job_timeout_seconds: int = 3600,
                    max_imbalance: float = 3.0) -> list[str]:
    errors: list[str] = []
    seen = set()
    durations = []
    for s in shards:
        name = (s.get("shard") or "").strip()
        if not name:
            errors.append("shard without name")
            continue
        if name in seen:
            errors.append(f"duplicate shard {name}")
        seen.add(name)
        dur = s.get("duration_seconds")
        if dur is None:
            errors.append(f"shard {name} without duration_seconds")
            continue
        if dur <= 0:
            errors.append(f"shard {name} non-positive duration {dur}")
            continue
        durations.append(dur)
        if dur > budget_seconds:
            errors.append(
                f"shard {name} {dur}s over budget {budget_seconds}s")
        if dur > job_timeout_seconds * 0.8:
            errors.append(
                f"shard {name} {dur}s leaves no headroom to job timeout "
                f"{job_timeout_seconds}s")
    if not shards:
        errors.append("no shards reported")
    if len(durations) >= 2:
        ratio = max(durations) / min(durations)
        if ratio > max_imbalance:
            errors.append(
                f"shard imbalance {ratio:.1f}x over bound {max_imbalance}x")
    return errors


def main() -> int:
    shards = [{"shard": "id-0", "duration_seconds": 600},
              {"shard": "id-1", "duration_seconds": 900}]
    errs = validate_shards(shards)
    print("id_shard_runtime_budget_guard self-check:", errs or "ok")
    return 1 if errs else 0


if __name__ == "__main__":
    sys.exit(main())
