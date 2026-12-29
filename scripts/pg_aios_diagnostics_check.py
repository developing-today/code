#!/usr/bin/env python3
"""PostgreSQL 18 pg_aios async-I/O diagnostics (#26535).

Evaluates a pg_aios snapshot (the pg_aios view / pg_stat_io AIO
counters): AIO must actually be enabled (io_method != sync) before
any async conclusion is drawn, in-flight counts must stay within the
configured io_max_concurrency / io_workers envelope, and a worked
diagnostic scenario must name the bottleneck it claims (worker-bound,
concurrency-bound, or sync fallback).  Diagnostics only; no
production configuration is changed.  Related: #26557/#26574
(pg_overexplain).  Refs #21513.
"""

from __future__ import annotations

import sys

IO_METHODS = {"sync", "worker", "io_uring"}


def evaluate_snapshot(snap):
    """Return findings list for a pg_aios/pg_stat_io snapshot dict."""
    findings = []
    method = str(snap.get("io_method", "")).lower()
    if method not in IO_METHODS:
        findings.append(
            {
                "code": "unknown-io-method",
                "detail": f"io_method={method!r} not in {sorted(IO_METHODS)}",
            }
        )
        return findings
    in_flight = snap.get("in_flight", 0)
    max_conc = snap.get("io_max_concurrency")
    workers = snap.get("io_workers")
    if method == "sync" and in_flight:
        findings.append(
            {
                "code": "sync-with-inflight",
                "detail": "io_method=sync cannot have async I/O in flight; snapshot is stale or mislabelled",
            }
        )
    if method == "worker" and not workers:
        findings.append(
            {
                "code": "worker-without-workers",
                "detail": "io_method=worker requires io_workers >= 1",
            }
        )
    if max_conc is not None and in_flight > max_conc:
        findings.append(
            {
                "code": "over-concurrency",
                "detail": f"in_flight {in_flight} exceeds io_max_concurrency {max_conc}",
            }
        )
    if snap.get("aio_completed", 0) and method == "sync":
        findings.append(
            {
                "code": "sync-completed-aio",
                "detail": "AIO completions recorded while io_method=sync; counters predate a restart/config change",
            }
        )
    return findings


def classify_bottleneck(snap):
    """Name the bottleneck a snapshot supports, or 'none'/'sync'."""
    method = str(snap.get("io_method", "")).lower()
    if method == "sync":
        return "sync-fallback"
    in_flight = snap.get("in_flight", 0)
    max_conc = snap.get("io_max_concurrency") or 0
    workers = snap.get("io_workers") or 0
    queued = snap.get("queued", 0)
    if max_conc and in_flight >= max_conc and queued:
        return "concurrency-bound"
    if method == "worker" and workers and in_flight >= workers and queued:
        return "worker-bound"
    return "none"


WORKED_SCENARIO = {
    "snapshot": {
        "io_method": "worker",
        "io_workers": 3,
        "io_max_concurrency": 64,
        "in_flight": 3,
        "queued": 40,
        "aio_completed": 1200,
    },
    "claim": "worker-bound",
    "action": "raise io_workers before io_max_concurrency; the "
    "concurrency ceiling is not the binding limit",
}


def validate_scenario(scenario):
    actual = classify_bottleneck(scenario["snapshot"])
    findings = evaluate_snapshot(scenario["snapshot"])
    if actual != scenario["claim"]:
        findings.append(
            {
                "code": "claim-mismatch",
                "detail": f"claimed {scenario['claim']}, snapshot shows {actual}",
            }
        )
    return {"valid": not findings, "bottleneck": actual, "findings": findings}


def main(argv=None):
    result = validate_scenario(WORKED_SCENARIO)
    print(
        f"pg_aios diagnostics: bottleneck={result['bottleneck']} "
        f"valid={result['valid']}"
    )
    for finding in result["findings"]:
        print(f"  {finding['code']}: {finding['detail']}")
    return 0 if result["valid"] else 1


if __name__ == "__main__":
    sys.exit(main())
