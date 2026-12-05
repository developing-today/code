#!/usr/bin/env python3
"""Deterministic runner for the mergeable stats rollup oracle (issue #20124).

Run: python3 -I scripts/stats/test_stats_rollup_oracle.py [SEEDS]
(stdlib only, pytest-free; default 200 seeds)

For each seed: generate raw events, build (hour, group) partial states,
merge them into (day, group) cells in a shuffled order (checking merge
commutativity/associativity), and compare against the exact oracle from
the raw samples.

Invariants (exit 1 if any fails):
  I1 conservation: day counts sum to the number of raw events
  I2 exact-mergeable stats equal the oracle: count, sum, min, max, mode
  I3 float stats match the oracle within rel 1e-9: mean, sample stddev
  I4 sketch quantiles are within ALPHA relative error of the oracle, for
     Q1, median, Q3, p90, p99, p99.9
Cells with fewer than P999_MIN_SAMPLES samples cannot resolve p99.9; the
run reports those cells as unresolved (the p99.9 figure for such a cell is
not evidence either way). Also reports a storage comparison between raw
events and rollup states (seed 0).
"""
import math
import random
import sys
from collections import defaultdict
from pathlib import Path

# The done check runs under `python3 -I`, whose safe-path mode drops the
# script's own directory from sys.path; add it back so the sibling oracle
# module imports regardless of the caller's working directory.
sys.path.insert(0, str(Path(__file__).resolve().parent))

from stats_rollup_oracle import (
    ALPHA, HOURS, N_EVENTS, P999_MIN_SAMPLES, QUANTILES, State, gen_events,
    group_key, merge, oracle_stats, state_bytes, state_stats,
)


def run_seed(seed, report):
    rng = random.Random(seed)
    events = gen_events(rng)
    failures = []

    hour_cells = {}
    for e in events:
        key = (e["hour"], group_key(e))
        if key not in hour_cells:
            hour_cells[key] = State()
        hour_cells[key].add(e["ms"])

    day_groups = defaultdict(list)
    for (hour, gk), st in hour_cells.items():
        day_groups[(hour // 24, gk)].append((hour, st))

    raw_by_cell = defaultdict(list)
    for e in events:
        raw_by_cell[(e["day"], group_key(e))].append(e["ms"])

    total_count = 0
    for cell, parts in day_groups.items():
        rng.shuffle(parts)
        merged = State()
        for _, st in parts:
            merged = merge(merged, st)
        samples = raw_by_cell[cell]
        oracle = oracle_stats(samples)
        got = state_stats(merged)
        total_count += got["count"]

        for k in ("count", "sum", "min", "max", "mode"):
            if got[k] != oracle[k]:
                failures.append((seed, cell, k, got[k], oracle[k]))
        for k in ("mean", "stddev"):
            if oracle[k] is None:
                if got[k] is not None:
                    failures.append((seed, cell, k, got[k], None))
            elif not math.isclose(got[k], oracle[k], rel_tol=1e-9, abs_tol=1e-12):
                failures.append((seed, cell, k, got[k], oracle[k]))

        for name in QUANTILES:
            exact = oracle[name]
            approx = got[name]
            rel = abs(approx - exact) / exact
            report["max_rel_err"][name] = max(report["max_rel_err"][name], rel)
            if rel > ALPHA + 1e-9:
                failures.append((seed, cell, name, approx, exact))

        if oracle["count"] < P999_MIN_SAMPLES:
            report["p999_unresolved_cells"] += 1
        report["cells"] += 1

    if total_count != len(events):
        failures.append((seed, "conservation", total_count, len(events)))

    if seed == 0:
        import json
        raw_bytes = sum(len(json.dumps(e, separators=(",", ":"))) for e in events)
        hour_bytes = sum(state_bytes(st) for st in hour_cells.values())
        day_states = {}
        for (day, gk), parts in day_groups.items():
            m = State()
            for _, st in parts:
                m = merge(m, st)
            day_states[(day, gk)] = m
        day_bytes = sum(state_bytes(st) for st in day_states.values())
        report["storage"] = {
            "events": len(events),
            "raw_bytes": raw_bytes,
            "hour_cells": len(hour_cells),
            "hour_state_bytes": hour_bytes,
            "day_cells": len(day_states),
            "day_state_bytes": day_bytes,
        }
    return failures


def main():
    seeds = int(sys.argv[1]) if len(sys.argv) > 1 else 200
    if seeds < 200:
        print("note: fewer than 200 seeds requested; the property target is >= 200")
    report = {
        "max_rel_err": {k: 0.0 for k in QUANTILES},
        "p999_unresolved_cells": 0,
        "cells": 0,
        "storage": {},
    }
    all_failures = []
    for seed in range(seeds):
        all_failures.extend(run_seed(seed, report))

    print(f"seeds={seeds} events_per_seed={N_EVENTS} hours={HOURS} alpha={ALPHA}")
    print(f"day-group cells checked={report['cells']}")
    print("invariants: conservation, exact merge (count/sum/min/max/mode), "
          "float merge (mean/stddev, rel 1e-9), quantile rel err <= alpha")
    print("max observed relative error per quantile:")
    for name in QUANTILES:
        print(f"  {name:>6}: {report['max_rel_err'][name]:.6f}  (bound {ALPHA})")
    print(f"p99.9 unresolved: cells with n < {P999_MIN_SAMPLES} samples: "
          f"{report['p999_unresolved_cells']} of {report['cells']}")
    st = report["storage"]
    print(f"storage (seed 0): events={st['events']} raw={st['raw_bytes']}B "
          f"hour_cells={st['hour_cells']} hour_states={st['hour_state_bytes']}B "
          f"day_cells={st['day_cells']} day_states={st['day_state_bytes']}B")
    print(f"  raw bytes/event={st['raw_bytes'] / st['events']:.1f}; "
          f"day-state/raw={st['day_state_bytes'] / st['raw_bytes']:.3f}")
    if all_failures:
        print(f"FAIL: {len(all_failures)} invariant violations, first 5:")
        for f in all_failures[:5]:
            print("  ", f)
        sys.exit(1)
    print("PASS")


if __name__ == "__main__":
    main()
