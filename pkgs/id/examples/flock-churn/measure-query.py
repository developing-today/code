#!/usr/bin/env python3
"""Operator contract: `python3 -I measure-query.py`; it accepts no arguments."""
# ABI boundary: native CLI benchmark harness driving the `flecs` host binary
# and emitting NDJSON for summarize-query.py; invokes no Wasm guest exports
# from ../roc-world/ABI.md (`plaza_*`, v1) or ../roc-web-wasm/ABI.md (`web_*`, v1).

import hashlib
import json
import os
from pathlib import Path
import platform
import statistics
import subprocess
import sys


def capture(*argv):
    return subprocess.check_output(argv, text=True).strip()


def sample(exe, n, rate, groups, lifetime, cache):
    command = [exe, "flecs", str(n), str(rate), str(groups), lifetime, cache]
    result = subprocess.run(command, text=True, capture_output=True)
    if result.returncode != 0:
        return {
            "status": "failed",
            "host": "flecs",
            "accepted": n,
            "replace_percent": rate,
            "groups": groups,
            "query_lifetime": lifetime.replace("-", "_"),
            "query_cache": cache,
            "exit_code": result.returncode,
            "error": (result.stderr or result.stdout)[-4000:],
        }
    return json.loads(result.stdout)


def measure():
    logical = min(os.sched_getaffinity(0))
    os.sched_setaffinity(0, {logical})
    model = next(
        line.split(":", 1)[1].strip()
        for line in Path("/proc/cpuinfo").read_text().splitlines()
        if line.startswith("model name")
    )
    exe = Path(os.environ.get("CARGO_TARGET_DIR", "target")) / "release/id-flock-churn"
    lifetimes = ["per-call", "held"]
    caches = ["none", "auto", "all"]
    plans = [(lifetime, cache) for lifetime in lifetimes for cache in caches]
    print(json.dumps({
        "experiment": "flecs-query-lifetime-cache",
        "revision": capture("git", "rev-parse", "HEAD"),
        "host": platform.system(),
        "cpu": model,
        "logical": logical,
        "compiler": capture("rustc", "-V"),
        "binary_sha256": hashlib.sha256(exe.read_bytes()).hexdigest(),
        "lock_sha256": hashlib.sha256(Path("Cargo.lock").read_bytes()).hexdigest(),
        "query_lifetimes": lifetimes,
        "query_cache_kinds": caches,
        "fields_ns": ["apply", "update", "query", "export_sorted", "export_dense"],
        "query_cache_invalidation": "included in apply_ns during structural edits",
        "query_lifecycle": "per-call create/destroy are inside query_ns; held setup/destroy are separate",
    }), flush=True)

    for n in (1000, 10000):
        for rate in (0, 1, 10):
            for groups in (2, 8, 32):
                for trial in range(4):
                    ordered = plans[trial:] + plans[:trial]
                    for lifetime, cache in ordered:
                        record = sample(exe, n, rate, groups, lifetime, cache)
                        if record.get("status") == "failed":
                            record["trial"] = trial
                            print(json.dumps(record, separators=(",", ":")), flush=True)
                            continue
                        ticks = record["tick_ns"]
                        if (
                            len(ticks) != 120
                            or any(len(tick) != 5 or any(t < 0 for t in tick) for tick in ticks)
                            or record["accepted"] != n
                            or record["host"] != "flecs"
                            or record["replace_percent"] != rate
                            or record["groups"] != groups
                            or record["workers"] != 1
                            or record["query_lifetime"] != lifetime.replace("-", "_")
                            or record["query_cache"] != cache
                            or any(record[key] < 0 for key in (
                                "build_ns", "query_setup_ns", "query_warmup_ns",
                                "query_create_ns", "query_destroy_ns"
                            ))
                            or not record["peak_kib"]
                        ):
                            raise ValueError("incomplete or unexpected Flecs query sample")
                        phases = list(zip(*ticks, strict=True))
                        phases.append([sum(tick) for tick in ticks])
                        record["median_ns"] = [statistics.median(values) for values in phases]
                        record["p95_ns"] = [sorted(values)[113] for values in phases]
                        record["trial"] = trial
                        print(json.dumps(record, separators=(",", ":")), flush=True)


if __name__ == "__main__":
    if len(sys.argv) != 1:
        sys.exit("usage: python3 -I measure-query.py")
    measure()
