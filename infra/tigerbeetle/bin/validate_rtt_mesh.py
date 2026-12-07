#!/usr/bin/env python3
"""Validate recorded RTT data offline; never provision or probe a network.

Full CLI contract (strict argparse, no option abbreviations):
  validate_rtt_mesh.py --input PATH --max-p95-ms NUMBER
      --max-loss-fraction NUMBER --min-successful-samples INTEGER
  Optional: -h / --help. No positionals or other options. Both --key=value
  and --key value work. All arguments and policy bounds are validated before
  opening input. Exit 0: pass; 1: policy gate failed; 2: usage/input error.
"""

import argparse
import json
import math
from pathlib import Path
import sys


MIN_DURATION_SECONDS = 24 * 60 * 60


def finite_nonnegative(value):
    if isinstance(value, bool) or not isinstance(value, (int, float)):
        return False
    try:
        return math.isfinite(value) and value >= 0
    except OverflowError:
        return False


def validate_policy(max_p95_ms, max_loss_fraction, min_successful_samples):
    if not finite_nonnegative(max_p95_ms):
        raise ValueError("max-p95-ms must be finite and nonnegative")
    if not finite_nonnegative(max_loss_fraction) or max_loss_fraction > 1:
        raise ValueError("max-loss-fraction must be finite and in [0, 1]")
    if type(min_successful_samples) is not int or min_successful_samples < 2:
        raise ValueError("min-successful-samples must be an integer >= 2")


def exact_keys(value, keys, label):
    if not isinstance(value, dict) or set(value) != set(keys):
        raise ValueError(f"{label} must have exactly these fields: {', '.join(keys)}")


def validate_mesh(data, *, max_p95_ms, max_loss_fraction, min_successful_samples):
    """Return sorted metrics and gate decisions; raise ValueError for malformed data.

    Policy gates are inclusive. Percentiles exclude null (lost) samples and use
    nearest rank. A zero-success path has null percentiles and cannot pass.
    Declared duration is checked, not independently verified by this tool.
    """
    validate_policy(max_p95_ms, max_loss_fraction, min_successful_samples)
    exact_keys(data, ("sites", "paths"), "mesh")
    sites = data["sites"]
    if (
        not isinstance(sites, list)
        or len(sites) != 3
        or any(
            not isinstance(site, str) or not site.strip() or site != site.strip()
            for site in sites
        )
        or len(set(sites)) != 3
    ):
        raise ValueError(
            "sites must contain exactly three unique nonblank, trimmed strings"
        )
    if not isinstance(data["paths"], list):
        raise ValueError("paths must be an array")
    expected = {(a, b) for a in sites for b in sites if a != b}
    records = {}
    for path in data["paths"]:
        exact_keys(
            path, ("source", "destination", "duration_seconds", "samples_ms"), "path"
        )
        source, destination = path["source"], path["destination"]
        if (
            not isinstance(source, str)
            or not isinstance(destination, str)
            or source not in sites
            or destination not in sites
            or source == destination
        ):
            raise ValueError("path endpoints must be distinct inventory sites")
        key = (source, destination)
        if key in records:
            raise ValueError(f"duplicate directed path: {source} -> {destination}")
        duration = path["duration_seconds"]
        if not finite_nonnegative(duration) or duration < MIN_DURATION_SECONDS:
            raise ValueError(
                f"{source} -> {destination}: duration_seconds must be finite and >= 86400"
            )
        samples = path["samples_ms"]
        if not isinstance(samples, list):
            raise ValueError(f"{source} -> {destination}: samples_ms must be an array")
        if any(
            value is not None and not finite_nonnegative(value) for value in samples
        ):
            raise ValueError(
                f"{source} -> {destination}: samples must be null or finite nonnegative numbers"
            )
        records[key] = path
    missing = expected - records.keys()
    if missing:
        names = ", ".join(f"{a} -> {b}" for a, b in sorted(missing))
        raise ValueError(f"missing directed paths: {names}")

    results = []
    for source, destination in sorted(records):
        record = records[source, destination]
        samples = record["samples_ms"]
        successes = sorted(value for value in samples if value is not None)
        total, count = len(samples), len(successes)
        lost = total - count
        # No attempts is not zero loss and must not accidentally pass the gate.
        loss = lost / total if total else None
        percentiles = {
            f"p{percent}_ms": successes[(percent * count + 99) // 100 - 1]
            if count
            else None
            for percent in (50, 95, 99)
        }
        failures = []
        if count < min_successful_samples:
            failures.append("insufficient successful samples")
        if loss is None or loss > max_loss_fraction:
            failures.append("loss exceeds policy or no attempts recorded")
        if percentiles["p95_ms"] is None or percentiles["p95_ms"] > max_p95_ms:
            failures.append("p95 exceeds policy or no successful samples")
        results.append(
            {
                "source": source,
                "destination": destination,
                "duration_seconds": record["duration_seconds"],
                "attempted_samples": total,
                "successful_samples": count,
                "lost_samples": lost,
                "loss_fraction": loss,
                **percentiles,
                "passed": not failures,
                "failures": failures,
            }
        )
    return {
        "passed": all(path["passed"] for path in results),
        "sites": sorted(sites),
        "policy": {
            "max_p95_ms": max_p95_ms,
            "max_loss_fraction": max_loss_fraction,
            "min_successful_samples": min_successful_samples,
            "min_duration_seconds": MIN_DURATION_SECONDS,
        },
        "paths": results,
    }


def reject_constant(value):
    raise ValueError(f"nonfinite JSON constant: {value}")


def unique_object(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise ValueError(f"duplicate JSON field: {key}")
        result[key] = value
    return result


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--input", required=True, type=Path)
    parser.add_argument("--max-p95-ms", required=True, type=float)
    parser.add_argument("--max-loss-fraction", required=True, type=float)
    parser.add_argument("--min-successful-samples", required=True, type=int)
    args = parser.parse_args(argv)
    try:
        validate_policy(
            args.max_p95_ms, args.max_loss_fraction, args.min_successful_samples
        )
    except ValueError as error:
        parser.error(str(error))
    try:
        with args.input.open(encoding="utf-8") as stream:
            data = json.load(
                stream, parse_constant=reject_constant, object_pairs_hook=unique_object
            )
        report = validate_mesh(
            data,
            max_p95_ms=args.max_p95_ms,
            max_loss_fraction=args.max_loss_fraction,
            min_successful_samples=args.min_successful_samples,
        )
    except (OSError, UnicodeError, ValueError, RecursionError) as error:
        print(f"invalid RTT mesh: {error}", file=sys.stderr)
        return 2
    print(json.dumps(report, indent=2, sort_keys=True, allow_nan=False))
    return 0 if report["passed"] else 1


if __name__ == "__main__":
    sys.exit(main())
