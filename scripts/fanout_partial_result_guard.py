#!/usr/bin/env python3
"""Fan-out partial-result guard (#25924).

Multi-level scatter-gather aggregators return consolidated
partial results when per-query deadlines expire under stragglers.
A partial answer is only honest if it is timeout-bounded, says
it is partial, names its leaf coverage, and is never served as
authoritative/complete. Tree depth follows L = ceil(log_F(N)).
Pure core; live aggregators stay with the umbrella.
"""

from __future__ import annotations

import math
from dataclasses import dataclass

DEADLINE_SLACK = 0.10  # return may overrun the deadline by 10%
COVERAGE_TOLERANCE = 0.001


@dataclass(frozen=True)
class FanoutReport:
    aggregator: str
    total_leaves: int = 100
    responded_leaves: int = 100
    error_leaves: int = 0
    deadline_ms: float = 500.0
    elapsed_ms: float = 320.0
    partial: bool = False
    coverage_ratio: float | None = 1.0
    fanout: int = 10
    depth: int = 2
    missing_leaves: int | None = None
    stragglers_named: bool = True
    authoritative: bool = True


def expected_depth(total_leaves: int, fanout: int) -> int:
    """L = ceil(log_F(N)); a single leaf needs no aggregation level."""
    if total_leaves <= 1:
        return 0
    return math.ceil(math.log(total_leaves) / math.log(fanout))


def coverage(report: FanoutReport) -> float:
    if report.total_leaves <= 0:
        return 0.0
    return report.responded_leaves / report.total_leaves


def validate(items) -> list:
    f = []
    for it in items:
        p = f"{it.aggregator}:"
        if it.total_leaves <= 0:
            f.append(f"{p} total leaves must be positive")
            continue
        if not 0 <= it.responded_leaves <= it.total_leaves:
            f.append(
                f"{p} responded leaves {it.responded_leaves} "
                f"outside 0..{it.total_leaves}"
            )
        if (
            it.error_leaves < 0
            or it.responded_leaves + it.error_leaves > it.total_leaves
        ):
            f.append(f"{p} responded+error leaves exceed total")
        if it.deadline_ms <= 0:
            f.append(f"{p} deadline must be positive (timeout-bounded)")
        elif it.elapsed_ms > it.deadline_ms * (1 + DEADLINE_SLACK):
            f.append(
                f"{p} elapsed {it.elapsed_ms}ms exceeded deadline "
                f"{it.deadline_ms}ms beyond slack"
            )
        if it.elapsed_ms < 0:
            f.append(f"{p} elapsed cannot be negative")
        actual = coverage(it)
        if it.coverage_ratio is None:
            f.append(f"{p} leaf-coverage telemetry missing")
        elif abs(it.coverage_ratio - actual) > COVERAGE_TOLERANCE:
            f.append(
                f"{p} coverage ratio {it.coverage_ratio} does not "
                f"match responded/total {actual:.3f}"
            )
        incomplete = it.responded_leaves < it.total_leaves
        if incomplete and not it.partial:
            f.append(
                f"{p} incomplete coverage served as complete (partial not reported)"
            )
        if it.partial and not incomplete:
            f.append(f"{p} partial claimed but coverage is full")
        if it.partial and it.authoritative:
            f.append(f"{p} partial result served as authoritative")
        if it.partial and not it.stragglers_named:
            f.append(f"{p} partial result does not name stragglers")
        missing = it.total_leaves - it.responded_leaves
        if it.missing_leaves is not None and it.missing_leaves != missing:
            f.append(
                f"{p} missing leaves {it.missing_leaves} != total-responded {missing}"
            )
        if it.fanout < 2:
            f.append(f"{p} fanout must be at least 2")
        elif it.depth != expected_depth(it.total_leaves, it.fanout):
            f.append(
                f"{p} depth {it.depth} != ceil(log_{it.fanout}"
                f"({it.total_leaves})) = "
                f"{expected_depth(it.total_leaves, it.fanout)}"
            )
    return f


def self_check() -> None:
    good = FanoutReport("agg")
    assert validate([good]) == [], validate([good])
    partial = FanoutReport(
        "agg",
        responded_leaves=80,
        partial=True,
        coverage_ratio=0.8,
        missing_leaves=20,
        authoritative=False,
        elapsed_ms=500.0,
    )
    assert validate([partial]) == [], validate([partial])
    bad = FanoutReport("agg", responded_leaves=80, coverage_ratio=1.0)
    assert validate([bad]), "incomplete-as-complete must be flagged"


if __name__ == "__main__":
    self_check()
    print("fanout_partial_result_guard: ok")
