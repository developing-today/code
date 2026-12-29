#!/usr/bin/env python3
"""PostgreSQL pg_stat_statements eviction telemetry check (#26477).

Health-check template + evaluator: pg_stat_statements keeps at most
``pg_stat_statements.max`` distinct normalized queries; past that the
least-used entries are deallocated (evicted), and the cumulative
``dealloc`` counter in ``pg_stat_statements_info`` is the only signal
that the working set no longer fits. A rising dealloc rate means the
top-queries view is silently dropping statements, so alert on the
rate, size ``max`` from the observed distinct-query count, and verify
``compute_query_id`` is on (with it off, queryid is 0 and entries
aggregate into garbage).

Source supplement: research-supplement-postgresql-pg-stat-statements-21513-b236-v1
Refs #21513, #18437, #20785.
"""

from __future__ import annotations

import math
from dataclasses import dataclass

DEFAULT_MAX = 5000
# Deallocations per hour above which the eviction alert fires by
# default: any sustained eviction loses statements, so keep it low.
DEFAULT_DEALLOC_PER_HOUR = 1.0


@dataclass(frozen=True)
class Finding:
    severity: str  # "error" | "warning" | "info"
    code: str
    message: str


@dataclass(frozen=True)
class Sample:
    ts: float  # epoch seconds
    dealloc: int  # pg_stat_statements_info.dealloc (cumulative)
    stats_reset: float | None = None  # epoch seconds, if known


def health_check_sql() -> str:
    """The template query a scrape/health check runs each interval."""
    return (
        "-- pg_stat_statements eviction health check (#26477)\n"
        "SELECT i.dealloc,\n"
        "       i.stats_reset,\n"
        "       current_setting('pg_stat_statements.max')::int AS max_entries,\n"
        "       current_setting('compute_query_id') AS compute_query_id,\n"
        "       current_setting('pg_stat_statements.track') AS track,\n"
        "       (SELECT count(*) FROM pg_stat_statements) AS entries\n"
        "FROM pg_stat_statements_info AS i;\n"
    )


def _segments(samples: list[Sample]) -> list[list[Sample]]:
    """Split on counter resets: dealloc going backwards, or a new
    stats_reset, starts a fresh segment (rates never span a reset)."""
    segments: list[list[Sample]] = []
    for sample in sorted(samples, key=lambda s: s.ts):
        if segments:
            prev = segments[-1][-1]
            reset = sample.dealloc < prev.dealloc or (
                sample.stats_reset is not None
                and prev.stats_reset is not None
                and sample.stats_reset != prev.stats_reset
            )
            if not reset:
                segments[-1].append(sample)
                continue
        segments.append([sample])
    return segments


def dealloc_rate_per_hour(samples: list[Sample]) -> float | None:
    """Evictions/hour over the latest reset-free segment, or None
    when the segment has <2 samples or zero elapsed time."""
    if not samples:
        return None
    segment = _segments(samples)[-1]
    if len(segment) < 2:
        return None
    first, last = segment[0], segment[-1]
    elapsed = last.ts - first.ts
    if elapsed <= 0:
        return None
    return (last.dealloc - first.dealloc) / elapsed * 3600.0


def recommended_max(distinct_queries: int, headroom: float = 2.0) -> int:
    """Size pg_stat_statements.max: headroom over the observed
    distinct normalized queries, rounded up to a whole thousand,
    never below the PostgreSQL default."""
    if distinct_queries < 0:
        raise ValueError("distinct_queries must be >= 0")
    if headroom < 1.0:
        raise ValueError("headroom must be >= 1.0")
    sized = math.ceil(distinct_queries * headroom / 1000.0) * 1000
    return max(DEFAULT_MAX, sized)


def assess(
    samples: list[Sample],
    *,
    max_entries: int = DEFAULT_MAX,
    distinct_queries: int | None = None,
    compute_query_id: str = "auto",
    track: str = "top",
    threshold_per_hour: float = DEFAULT_DEALLOC_PER_HOUR,
    now: float | None = None,
) -> list[Finding]:
    """Evaluate one health-check observation set."""
    findings: list[Finding] = []
    if compute_query_id not in ("auto", "on", "off"):
        findings.append(
            Finding(
                "error",
                "bad-compute-query-id",
                f"compute_query_id={compute_query_id!r} is not auto/on/off",
            )
        )
    elif compute_query_id == "off":
        findings.append(
            Finding(
                "error",
                "compute-query-id-off",
                "compute_query_id=off: queryid is 0 for every statement, "
                "pg_stat_statements cannot aggregate; set it to on (or "
                "auto with pg_stat_statements loaded) and restart",
            )
        )
    if track not in ("top", "all", "none"):
        findings.append(
            Finding(
                "error",
                "bad-track",
                f"pg_stat_statements.track={track!r} is not top/all/none",
            )
        )
    elif track == "none":
        findings.append(
            Finding(
                "error", "track-none", "pg_stat_statements.track=none records nothing"
            )
        )
    if max_entries <= 0:
        findings.append(
            Finding(
                "error",
                "bad-max",
                f"pg_stat_statements.max={max_entries} must be positive",
            )
        )
    if distinct_queries is not None and max_entries > 0:
        want = recommended_max(distinct_queries)
        if distinct_queries >= max_entries:
            findings.append(
                Finding(
                    "error",
                    "working-set-exceeds-max",
                    f"{distinct_queries} distinct queries >= "
                    f"pg_stat_statements.max={max_entries}: eviction is "
                    f"certain; raise max to at least {want} (restart "
                    "required, it is a postmaster GUC)",
                )
            )
        elif want > max_entries:
            findings.append(
                Finding(
                    "warning",
                    "max-headroom-thin",
                    f"{distinct_queries} distinct queries against "
                    f"max={max_entries} leaves <2x headroom; consider "
                    f"max={want} at the next restart",
                )
            )
    rate = dealloc_rate_per_hour(samples)
    if rate is None:
        findings.append(
            Finding(
                "info",
                "insufficient-samples",
                "need >=2 dealloc samples in one reset-free segment to "
                "compute an eviction rate",
            )
        )
    elif rate > threshold_per_hour:
        findings.append(
            Finding(
                "error",
                "dealloc-rate-rising",
                f"pg_stat_statements dealloc rate {rate:.2f}/hour exceeds "
                f"{threshold_per_hour}/hour: statements are being evicted "
                "and the top-queries view is incomplete; raise "
                "pg_stat_statements.max or cut distinct-query churn",
            )
        )
    elif samples and samples[-1].dealloc > 0:
        findings.append(
            Finding(
                "info",
                "dealloc-flat",
                f"dealloc={samples[-1].dealloc} cumulative but rate "
                f"{rate:.2f}/hour is within threshold",
            )
        )
    if now is not None and samples:
        reset = max((s.stats_reset or 0) for s in samples)
        if reset and now - reset < 3600:
            findings.append(
                Finding(
                    "warning",
                    "recent-stats-reset",
                    "stats were reset within the last hour; dealloc "
                    "rates are not yet meaningful",
                )
            )
    return findings


def alert_rule(threshold_per_hour: float = DEFAULT_DEALLOC_PER_HOUR) -> dict:
    """Prometheus-style alert over an exported dealloc counter."""
    return {
        "alert": "PgStatStatementsEvicting",
        "expr": (
            f"rate(pg_stat_statements_dealloc_total[1h]) * 3600 > {threshold_per_hour}"
        ),
        "for": "30m",
        "labels": {"severity": "warning"},
        "annotations": {
            "summary": "pg_stat_statements is evicting statements",
            "description": (
                "dealloc rate above threshold: raise "
                "pg_stat_statements.max (postmaster GUC, "
                "restart) or reduce distinct queries."
            ),
        },
    }
