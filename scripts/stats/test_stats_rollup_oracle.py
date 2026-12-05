#!/usr/bin/env python3
"""Pytest-free deterministic runner for the D3-S5 rollup oracle."""

import importlib.util
from pathlib import Path
import sys


SEED_COUNT = 200


def load_oracle():
    source = Path(__file__).resolve().with_name("stats_rollup_oracle.py")
    spec = importlib.util.spec_from_file_location("stats_rollup_oracle", source)
    if spec is None or spec.loader is None:
        raise RuntimeError(f"cannot load oracle source at {source}")
    oracle = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(oracle)
    return oracle


def main():
    if len(sys.argv) != 1:
        print("usage: python3 -I scripts/stats/test_stats_rollup_oracle.py", file=sys.stderr)
        return 2

    oracle = load_oracle()
    report, failures = oracle.run_suite(SEED_COUNT)
    oracle.print_report(report, SEED_COUNT, failures)
    if report["cells"] == 0 or report["p999_undetermined_cells"] == 0:
        print("FAIL: unresolved p99.9 sample-count reporting was not exercised", file=sys.stderr)
        return 1
    if failures:
        return 1
    print("PASS")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
