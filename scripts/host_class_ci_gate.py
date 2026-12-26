#!/usr/bin/env python3
"""Host-class public-target CI gate core (#19978).

Pure core: no numeric threshold exists before the evidence records
do — a capacity profile must be selected (or explicitly left
unselected) and the world-month cost basis measured (or explicitly
left unmeasured); comparison is only against baselines from the
same host class and workload; a generic runner can validate
functional behaviour but can never pass a server-class target; a
missing or unqualified host fails visibly, never as a pass.
"""

from __future__ import annotations

import math


class GateError(ValueError):
    pass


def _evidence_state(evidence, field, done, explicit_none):
    value = evidence.get(field)
    if value not in (done, explicit_none):
        raise GateError(
            f"{field} must be {done!r} or {explicit_none!r}; "
            "absent evidence is not a state"
        )
    return value


def evaluate_gate(evidence, run, baseline=None):
    """Verdict for one capacity-gate run.

    ``evidence``: {capacity_profile: selected|unselected,
    cost_basis: measured|unmeasured}.
    ``run``: {host_class, qualified, workload, metric, percentile,
    samples, value, threshold}. ``baseline``: {host_class,
    workload} of the comparison record, when one is claimed.
    """
    if not isinstance(evidence, dict) or not isinstance(run, dict):
        raise GateError("evidence and run must be objects")
    profile = _evidence_state(evidence, "capacity_profile", "selected", "unselected")
    cost = _evidence_state(evidence, "cost_basis", "measured", "unmeasured")
    if profile == "unselected" or cost == "unmeasured":
        if run.get("threshold") is not None:
            raise GateError("numeric threshold set before evidence complete")
        return {
            "verdict": "not_gated",
            "reason": "evidence_incomplete",
            "capacity_profile": profile,
            "cost_basis": cost,
        }
    for field in ("host_class", "workload", "metric"):
        if not isinstance(run.get(field), str) or not run[field].strip():
            raise GateError(f"run missing {field}")
    if run.get("qualified") is not True:
        return {
            "verdict": "fail",
            "reason": "unqualified_host",
            "host_class": run["host_class"],
        }
    if baseline is not None:
        if (
            baseline.get("host_class") != run["host_class"]
            or baseline.get("workload") != run["workload"]
        ):
            return {"verdict": "fail", "reason": "baseline_class_mismatch"}
    samples = run.get("samples")
    if not isinstance(samples, int) or isinstance(samples, bool) or samples < 1:
        return {"verdict": "fail", "reason": "no_samples"}
    percentile = run.get("percentile")
    if (
        isinstance(percentile, bool)
        or not isinstance(percentile, (int, float))
        or not 0 < percentile <= 100
    ):
        raise GateError("percentile must be explicit in (0, 100]")
    value, threshold = run.get("value"), run.get("threshold")
    for number, field in ((value, "value"), (threshold, "threshold")):
        if (
            isinstance(number, bool)
            or not isinstance(number, (int, float))
            or not math.isfinite(number)
        ):
            return {"verdict": "fail", "reason": f"missing_{field}"}
    if value > threshold:
        return {
            "verdict": "fail",
            "reason": "regression",
            "metric": run["metric"],
            "value": value,
            "threshold": threshold,
        }
    return {
        "verdict": "pass",
        "metric": run["metric"],
        "host_class": run["host_class"],
        "percentile": percentile,
        "samples": samples,
    }


def _self_check():
    evidence = {"capacity_profile": "selected", "cost_basis": "measured"}
    run = {
        "host_class": "server-a",
        "qualified": True,
        "workload": "w",
        "metric": "p95_ms",
        "percentile": 95,
        "samples": 30,
        "value": 90.0,
        "threshold": 100.0,
    }
    assert evaluate_gate(evidence, run)["verdict"] == "pass"
    assert evaluate_gate(evidence, {**run, "qualified": False})["verdict"] == "fail"
    assert (
        evaluate_gate(
            {"capacity_profile": "unselected", "cost_basis": "unmeasured"},
            {**run, "threshold": None},
        )["verdict"]
        == "not_gated"
    )
    print("host_class_ci_gate self-check ok")


if __name__ == "__main__":
    _self_check()
