#!/usr/bin/env python3
"""OTel sumconnector multi-dimension regression check (#25816).

The sumconnector aggregates a metric by a set of dimension attributes.
A known failure mode (upstream issue #48776) inflated the summed value
by the number of dimensions: ``sumVal * N`` for N dimension
attributes, because each input datapoint was added once per dimension
instead of once per dimension *combination*. This checker models the
aggregation -- every input contributes exactly once to exactly one
output series keyed by its full dimension tuple -- and validates
pipeline placement: for Prometheus backends the
deltatocumulativeprocessor must run after the sumconnector (the
connector emits delta sums; converting to cumulative first would
double-count across collection intervals), and the debug exporter
used in regression tests must sit downstream of the connector.
"""

import sys
from collections import defaultdict

TEMPORALITIES = ("delta", "cumulative")


def aggregate(datapoints, dimensions):
    """Sum datapoint values by full dimension tuple.

    Each datapoint is {"value": number, "attributes": {...}}. A
    datapoint missing a dimension attribute is grouped under None for
    that dimension (it is not dropped and not fanned out). Returns
    {dimension_tuple: total}. The grand total of the output always
    equals the grand total of the input, for any dimension count --
    that equality is the #48776 regression guard.
    """
    if not dimensions:
        raise ValueError("sumconnector needs at least one dimension")
    if len(set(dimensions)) != len(dimensions):
        raise ValueError(f"duplicate dimensions: {dimensions!r}")
    totals = defaultdict(float)
    for point in datapoints:
        attrs = point.get("attributes") or {}
        key = tuple(attrs.get(d) for d in dimensions)
        totals[key] += point["value"]
    return dict(totals)


def check_no_inflation(datapoints, dimensions):
    """Regression check: output total == input total, and no output
    series exceeds the sum of the inputs that map to it."""
    errors = []
    out = aggregate(datapoints, dimensions)
    in_total = sum(p["value"] for p in datapoints)
    out_total = sum(out.values())
    if out_total != in_total:
        errors.append(
            f"sumconnector inflated the total: in={in_total} "
            f"out={out_total} with {len(dimensions)} dimensions "
            "(sumVal * N regression, upstream #48776)"
        )
    # Per-series bound: recompute each series from its own inputs only.
    for key, total in out.items():
        members = [
            p["value"]
            for p in datapoints
            if tuple((p.get("attributes") or {}).get(d) for d in dimensions) == key
        ]
        if total != sum(members):
            errors.append(f"series {key!r} total {total} != member sum {sum(members)}")
    return errors


def convert_temporality(values, from_temporality, to_temporality, previous=None):
    """Delta <-> cumulative conversion for one series across intervals.

    ``values`` is the per-interval sequence; delta->cumulative is a
    running sum, cumulative->delta is successive differences (a reset,
    where the value drops, restarts from the new value)."""
    for t in (from_temporality, to_temporality):
        if t not in TEMPORALITIES:
            raise ValueError(f"unknown temporality: {t!r}")
    if from_temporality == to_temporality:
        return list(values)
    if from_temporality == "delta":
        out, running = [], previous or 0
        for v in values:
            running += v
            out.append(running)
        return out
    out, prev = [], previous or 0
    for v in values:
        out.append(v - prev if v >= prev else v)
        prev = v
    return out


def validate_pipeline(stages, backend="prometheus"):
    """Order check over pipeline stage names, e.g.
    ["receiver", "sumconnector", "deltatocumulative", "debug"].

    For Prometheus (cumulative) backends, deltatocumulative must come
    after sumconnector; a debug exporter used to observe the summed
    output must also be downstream of the connector."""
    errors = []
    if "sumconnector" not in stages:
        return ["pipeline has no sumconnector stage"]
    idx = stages.index("sumconnector")
    if backend == "prometheus":
        if "deltatocumulative" not in stages:
            errors.append(
                "prometheus backend needs deltatocumulative after "
                "sumconnector (connector emits delta sums)"
            )
        elif stages.index("deltatocumulative") < idx:
            errors.append(
                "deltatocumulative before sumconnector double-counts "
                "across intervals; place it after the connector"
            )
    if "debug" in stages and stages.index("debug") < idx:
        errors.append(
            "debug exporter before sumconnector cannot observe the "
            "summed output the regression test asserts on"
        )
    return errors


def audit(datapoints, dimensions, stages, backend="prometheus"):
    errors = check_no_inflation(datapoints, dimensions)
    errors += validate_pipeline(stages, backend)
    return errors


def _self_check():
    points = [
        {"value": 10, "attributes": {"service": "a", "region": "us"}},
        {"value": 5, "attributes": {"service": "a", "region": "us"}},
        {"value": 7, "attributes": {"service": "a", "region": "eu"}},
        {"value": 3, "attributes": {"service": "b", "region": "us"}},
    ]
    out = aggregate(points, ["service", "region"])
    assert out == {("a", "us"): 15, ("a", "eu"): 7, ("b", "us"): 3}
    assert sum(out.values()) == 25  # not 25 * 2 dimensions
    assert (
        audit(
            points,
            ["service", "region"],
            ["receiver", "sumconnector", "deltatocumulative", "debug"],
        )
        == []
    )
    assert validate_pipeline(["receiver", "deltatocumulative", "sumconnector"])
    assert convert_temporality([10, 5, 7], "delta", "cumulative") == [10, 15, 22]
    assert convert_temporality([10, 15, 3], "cumulative", "delta") == [10, 5, 3]
    print("otel_sumconnector_dimension_check self-check ok")


if __name__ == "__main__":
    _self_check()
    sys.exit(0)
