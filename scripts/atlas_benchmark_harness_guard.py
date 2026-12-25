#!/usr/bin/env python3
"""Atlas benchmark-harness guard (#9133, program #9106).

Latency/characteristic benchmarks across D1, R2, laptop redb and
laptop Turso at various shard levels AND as databases grow (size
is a dimension, not a fixed fixture), reporting economics (cost
per tenant / per query shape) alongside latency. The harness
names its oracle: workload, dataset sizes, metrics. Results are
recorded, tenant-placement findings cross-link #9135, Atlas
#9092's shard benchmarks are coordinated not duplicated, and open
questions are recorded, not silently settled. This guard names
each violation of that contract.
"""

STORES = {"d1", "r2", "laptop-redb", "laptop-turso"}


def evaluate(snap):
    f = []
    if set(snap.get("stores") or []) != STORES:
        f.append("store-matrix-incomplete")
    if len(snap.get("shard_levels") or []) < 2:
        f.append("shard-dimension-missing")
    if len(snap.get("dataset_sizes") or []) < 2:
        f.append("growth-dimension-missing")
    if not snap.get("reports_latency"):
        f.append("latency-not-reported")
    if not snap.get("reports_economics"):
        f.append("economics-not-reported")
    oracle = snap.get("oracle") or {}
    for key in ("workload", "dataset_sizes", "metrics"):
        if not oracle.get(key):
            f.append("oracle-unnamed")
            break
    if not snap.get("results_recorded"):
        f.append("results-not-recorded")
    if snap.get("placement_findings") and not snap.get("cross_linked_9135"):
        f.append("placement-findings-not-cross-linked")
    if snap.get("duplicates_9092"):
        f.append("duplicates-atlas-9092")
    if snap.get("open_questions_silently_settled"):
        f.append("open-question-silently-settled")
    return f


def _self_check():
    ok = {
        "stores": ["d1", "r2", "laptop-redb", "laptop-turso"],
        "shard_levels": [1, 8, 64],
        "dataset_sizes": ["10MB", "1GB", "10GB"],
        "reports_latency": True,
        "reports_economics": True,
        "oracle": {
            "workload": "mixed-read-write",
            "dataset_sizes": ["10MB", "1GB"],
            "metrics": ["p50", "p99", "cost-per-tenant"],
        },
        "results_recorded": True,
        "placement_findings": True,
        "cross_linked_9135": True,
        "duplicates_9092": False,
        "open_questions_silently_settled": False,
    }
    assert evaluate(ok) == []
    assert "growth-dimension-missing" in evaluate(dict(ok, dataset_sizes=["10MB"]))
    print("atlas_benchmark_harness_guard self-check OK")


if __name__ == "__main__":
    _self_check()
