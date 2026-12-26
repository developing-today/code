#!/usr/bin/env python3
"""pm-aggregator search latency/size budget core (#14060).

Bounded slice: the measured defects were 33s search and a 6.7 MB registry
twin shipped to the client. This guard pins budgets so the fix cannot
silently regress: p95 search latency, twin payload size, a hard query
timeout that reports itself (never an empty result masquerading as
"no matches"), and stale-index labelling. Live wiring stays open.
"""

from __future__ import annotations

import sys

MAX_P95_SEARCH_MS = 2_000
MAX_TWIN_BYTES = 1_000_000
MAX_QUERY_TIMEOUT_MS = 5_000


def _bad_int(v) -> bool:
    return not isinstance(v, int) or isinstance(v, bool)


def validate_budgets(report: dict) -> list[str]:
    findings: list[str] = []
    p95 = report.get("search_p95_ms")
    if _bad_int(p95) or p95 < 0:
        findings.append("search_p95_ms must be a measured non-negative integer")
    elif p95 > MAX_P95_SEARCH_MS:
        findings.append(f"search p95 {p95}ms exceeds budget {MAX_P95_SEARCH_MS}ms")
    twin = report.get("registry_twin_bytes")
    if _bad_int(twin) or twin < 0:
        findings.append("registry_twin_bytes must be a measured non-negative integer")
    elif twin > MAX_TWIN_BYTES:
        findings.append(
            f"registry twin {twin} bytes exceeds budget {MAX_TWIN_BYTES} "
            "(ship a delta or a server-side query, not the whole registry)"
        )
    timeout = report.get("query_timeout_ms")
    if _bad_int(timeout) or timeout <= 0 or timeout > MAX_QUERY_TIMEOUT_MS:
        findings.append(
            f"query_timeout_ms must be an integer in 1..{MAX_QUERY_TIMEOUT_MS}"
        )
    if report.get("timeout_returns_empty"):
        findings.append(
            "query timeout must report itself, never return an "
            "empty result that reads as 'no matches'"
        )
    if not report.get("stale_index_labelled"):
        findings.append("results from a stale index must be labelled stale")
    if not report.get("sample_count"):
        findings.append("latency claim needs a sample count (one run is not p95)")
    return findings


def _self_check() -> int:
    report = {
        "search_p95_ms": 800,
        "registry_twin_bytes": 400_000,
        "query_timeout_ms": 3_000,
        "stale_index_labelled": True,
        "sample_count": 200,
    }
    assert validate_budgets(report) == []
    assert validate_budgets(dict(report, search_p95_ms=33_000))
    assert validate_budgets(dict(report, registry_twin_bytes=6_700_000))
    print("pm_aggregator_search_latency_guard self-check OK")
    return 0


if __name__ == "__main__":
    sys.exit(_self_check())
