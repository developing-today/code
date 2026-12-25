#!/usr/bin/env python3
"""Benchmark regression-gate core (#5685).

Benchmarks without gates decay into dashboard decoration, and a gate
that cries wolf on noise gets disabled. This is the pure verdict
core for the per-interface benchmark programme: a metric regresses
only when the current median is worse than the baseline median by
more than the tolerance percentage AND more than an absolute noise
floor, with at least `min_samples` samples on both sides. Too few
samples is `insufficient-data`, never a silent pass; a metric with
no baseline is `no-baseline`, also never a pass. The overall gate
fails on any regression and is `unknown` when nothing regressed but
some metric could not be judged.
"""

import statistics

VERDICTS = frozenset(
    {"pass", "regression", "improvement", "insufficient-data", "no-baseline"}
)


def _median(samples):
    return statistics.median(samples)


def evaluate_metric(
    baseline,
    current,
    tolerance_pct=5.0,
    min_samples=5,
    noise_floor=0.0,
    lower_is_better=True,
):
    """Verdict dict for one interface metric's sample lists."""
    if not baseline:
        return {
            "verdict": "no-baseline",
            "baseline_median": None,
            "current_median": _median(current) if current else None,
        }
    if len(baseline) < min_samples or len(current) < min_samples:
        return {
            "verdict": "insufficient-data",
            "baseline_median": _median(baseline),
            "current_median": _median(current) if current else None,
            "baseline_n": len(baseline),
            "current_n": len(current),
        }
    base = _median(baseline)
    cur = _median(current)
    delta = cur - base
    worse = delta if lower_is_better else -delta
    limit = max(abs(base) * tolerance_pct / 100.0, noise_floor)
    if worse > limit:
        verdict = "regression"
    elif worse < -limit:
        verdict = "improvement"
    else:
        verdict = "pass"
    return {
        "verdict": verdict,
        "baseline_median": base,
        "current_median": cur,
        "delta_pct": (delta / abs(base) * 100.0) if base else None,
    }


def evaluate_gate(baselines, currents, **kw):
    """Per-metric verdicts plus the overall gate verdict.

    `baselines`/`currents` map metric name -> sample list. Metrics
    present only in `currents` are judged no-baseline; metrics only
    in `baselines` are reported missing-current under
    insufficient-data so a vanished benchmark cannot pass silently.
    """
    per_metric = {}
    for name in sorted(set(baselines) | set(currents)):
        per_metric[name] = evaluate_metric(
            baselines.get(name) or [], currents.get(name) or [], **kw
        )
    verdicts = {v["verdict"] for v in per_metric.values()}
    if "regression" in verdicts:
        gate = "fail"
    elif verdicts & {"insufficient-data", "no-baseline"}:
        gate = "unknown"
    else:
        gate = "pass"
    return {"gate": gate, "metrics": per_metric}
