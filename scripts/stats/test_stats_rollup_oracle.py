#!/usr/bin/env python3
"""Deterministic, pytest-free test runner for the stats rollup oracle.

Run: python3 -I scripts/stats/test_stats_rollup_oracle.py [SEEDS]

The named oracle is the exact raw-event calculation in
stats_rollup_oracle.oracle_stats: every rollup result is compared against
statistics computed directly from the raw samples, never against another
rollup. The runner exercises at least 200 seeds by default (a smaller
explicit SEEDS argument is honoured for iteration but reported as below
the property target). It passes only if, for every seed and every
(day, group) cell:

  - rollup partition/merge order preserves the raw event count
    (conservation);
  - count, sum, min, max and mode match the oracle exactly;
  - mean and sample standard deviation match within relative 1e-9;
  - DDSketch-style quantiles (Q1, median, Q3, p90, p99, p99.9) stay
    within alpha 0.01 relative error of the oracle.

p99.9 cells below 1,000 samples are reported as unresolved, not passes.
Standard library only; no live data, database files, or provider calls.
"""
import importlib.util
import pathlib
import sys

HERE = pathlib.Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location(
    "stats_rollup_oracle", HERE / "stats_rollup_oracle.py")
oracle = importlib.util.module_from_spec(spec)
spec.loader.exec_module(oracle)

MIN_SEEDS = 200


def parse_args(argv):
    # Operator script argument contract (#3352): the whole command line is
    # declared here -- zero or one positional SEEDS argument, nothing else.
    # Anything unaccounted for is a usage error (exit 2) before any work.
    if len(argv) > 2 or (len(argv) == 2 and not argv[1].isdigit()):
        print("usage: test_stats_rollup_oracle.py [SEEDS]", file=sys.stderr)
        sys.exit(2)
    return int(argv[1]) if len(argv) == 2 else MIN_SEEDS


def main():
    seeds = parse_args(sys.argv)
    if seeds < MIN_SEEDS:
        print(f"note: {seeds} seeds requested; the property target is >= {MIN_SEEDS}")
    report = {
        "max_rel_err": {k: 0.0 for k in oracle.QUANTILES},
        "p999_unresolved_cells": 0,
        "cells": 0,
        "storage": {},
    }
    failures = []
    for seed in range(seeds):
        failures.extend(oracle.run_seed(seed, report))

    print(f"seeds={seeds} events_per_seed={oracle.N_EVENTS} "
          f"hours={oracle.HOURS} alpha={oracle.ALPHA}")
    print(f"day-group cells checked={report['cells']}")
    print("oracle: exact raw-event statistics (oracle_stats in stats_rollup_oracle.py)")
    print("invariants: conservation, exact merge (count/sum/min/max/mode), "
          "float merge (mean/stddev, rel 1e-9), quantile rel err <= alpha")
    print("max observed relative error per quantile:")
    for name in oracle.QUANTILES:
        print(f"  {name:>6}: {report['max_rel_err'][name]:.6f}  (bound {oracle.ALPHA})")
    print(f"p99.9 cells below {oracle.P999_MIN_SAMPLES} samples (unresolved): "
          f"{report['p999_unresolved_cells']} of {report['cells']}")
    st = report["storage"]
    if st:
        print(f"storage (seed 0): events={st['events']} raw={st['raw_bytes']}B "
              f"hour_cells={st['hour_cells']} hour_states={st['hour_state_bytes']}B "
              f"day_cells={st['day_cells']} day_states={st['day_state_bytes']}B")
    if failures:
        print(f"FAIL: {len(failures)} invariant violations, first 5:")
        for f in failures[:5]:
            print("  ", f)
        sys.exit(1)
    print("PASS")


if __name__ == "__main__":
    main()
