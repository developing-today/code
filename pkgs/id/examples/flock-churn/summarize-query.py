#!/usr/bin/env python3
"""Operator contract: `python3 -I summarize-query.py < query-samples.ndjson`; no arguments."""
# Offline NDJSON summarizer for `measure-query.py`; invokes no Wasm guest ABI
# exports (see `../roc-web-wasm/ABI.md` for `roc-web-wasm` ABI v1).

from collections import defaultdict
import json
from statistics import median
import sys


def summarize(stream):
    header = json.loads(next(stream))
    if header.get("experiment") != "flecs-query-lifetime-cache":
        sys.exit("unexpected experiment header")
    groups = defaultdict(list)
    failures = []
    for line in stream:
        sample = json.loads(line)
        if sample.get("status") == "failed":
            failures.append(sample)
            continue
        key = (
            sample["accepted"],
            sample["replace_percent"],
            sample["groups"],
            sample["query_lifetime"],
            sample["query_cache"],
        )
        groups[key].append(sample)
    if failures:
        print(json.dumps(header, separators=(",", ":")))
        print("query executions failed; combinations are not classified as unsupported without review:")
        for failure in failures:
            print(
                failure["accepted"],
                f"{failure['replace_percent']}%",
                failure["groups"],
                failure["query_lifetime"],
                failure["query_cache"],
                f"trial={failure['trial']}",
                f"exit={failure['exit_code']}",
                failure["error"].replace("\n", " "),
            )
        sys.exit(1)
    expected = {
        (n, rate, group_count, lifetime, cache)
        for n in (1000, 10000)
        for rate in (0, 1, 10)
        for group_count in (2, 8, 32)
        for lifetime in ("per_call", "held")
        for cache in ("none", "auto", "all")
    }
    if set(groups) != expected:
        sys.exit("expected both query lifetimes and all three cache kinds for every workload")
    if any(sorted(s["trial"] for s in samples) != list(range(4)) for samples in groups.values()):
        sys.exit("each workload and query plan requires four trials")

    print(json.dumps(header, separators=(",", ":")))
    print("population replace groups lifetime cache build setup warmup create apply update query export_sorted export_dense destroy tick tick_p95 peak_kib")
    for key in sorted(groups):
        n, rate, group_count, lifetime, cache = key
        samples = groups[key]
        if any(len(s["median_ns"]) != 6 or len(s["p95_ns"]) != 6 for s in samples):
            sys.exit("sample does not contain both export strategies")
        phases = [median(v) for v in zip(*(s["median_ns"] for s in samples), strict=True)]
        values = [
            median(s["build_ns"] for s in samples),
            median(s["query_setup_ns"] for s in samples),
            median(s["query_warmup_ns"] for s in samples),
            median(s["query_create_ns"] for s in samples),
            *phases[:5],
            median(s["query_destroy_ns"] for s in samples),
            phases[5],
        ]
        p95 = median(s["p95_ns"][-1] for s in samples)
        peak = median(s["peak_kib"] for s in samples)
        print(
            n,
            f"{rate}%",
            group_count,
            lifetime,
            cache,
            *(round(value / 1000, 2) for value in values),
            round(p95 / 1000, 2),
            peak,
        )


if __name__ == "__main__":
    if len(sys.argv) != 1:
        sys.exit("usage: python3 -I summarize-query.py < query-samples.ndjson")
    summarize(sys.stdin)
