#!/usr/bin/env python3
"""OTel temporality conversion model + bounds checker (#25776).

deltatocumulativeprocessor accumulates delta points into cumulative series;
cumulativetodeltaprocessor differences cumulative points back to deltas.
Both are stateful per series: memory grows with series cardinality and stale
series must be evicted (``max_staleness``) or state leaks forever. This module
models both conversions (including counter-reset handling) and audits config
bounds.
"""

from __future__ import annotations

BYTES_PER_SERIES = 256  # key + last value + timestamps, order of magnitude


class DeltaToCumulative:
    def __init__(self, max_staleness_s):
        if max_staleness_s <= 0:
            raise ValueError("max_staleness_s must be positive")
        self.max_staleness_s = max_staleness_s
        self._state = {}  # series -> (cumulative, last_seen)

    def add(self, series, delta, now):
        if delta < 0:
            raise ValueError("delta point for a monotonic sum cannot be negative")
        self._evict(now)
        total, _ = self._state.get(series, (0.0, now))
        total += delta
        self._state[series] = (total, now)
        return total

    def _evict(self, now):
        stale = [
            s
            for s, (_, seen) in self._state.items()
            if now - seen > self.max_staleness_s
        ]
        for s in stale:
            del self._state[s]

    def series_count(self):
        return len(self._state)


class CumulativeToDelta:
    def __init__(self, max_staleness_s):
        if max_staleness_s <= 0:
            raise ValueError("max_staleness_s must be positive")
        self.max_staleness_s = max_staleness_s
        self._state = {}

    def add(self, series, cumulative, now):
        """Return the delta, or None for the first point of a series (no
        baseline yet -- emitting the full cumulative as a delta would
        double-count everything before the processor started). A decrease
        means the counter reset (process restart): the delta is the new
        cumulative value itself."""
        self._evict(now)
        prev = self._state.get(series)
        self._state[series] = (cumulative, now)
        if prev is None:
            return None
        if cumulative < prev[0]:
            return cumulative
        return cumulative - prev[0]

    def _evict(self, now):
        stale = [
            s
            for s, (_, seen) in self._state.items()
            if now - seen > self.max_staleness_s
        ]
        for s in stale:
            del self._state[s]

    def series_count(self):
        return len(self._state)


def audit(cfg):
    """cfg keys: processors (list), max_staleness_s, expected_series,
    memory_budget_bytes."""
    findings = []
    processors = cfg.get("processors", [])
    if "deltatocumulative" in processors and "cumulativetodelta" in processors:
        findings.append(
            (
                "warning",
                "both temporality converters in one pipeline: "
                "round-tripping loses the first point of every "
                "series and adds state for nothing",
            )
        )
    staleness = cfg.get("max_staleness_s")
    if staleness is None:
        findings.append(
            (
                "error",
                "max_staleness not set: state for dead series is "
                "never evicted and memory grows without bound",
            )
        )
    elif staleness <= 0:
        findings.append(("error", "max_staleness must be positive"))
    series = cfg.get("expected_series")
    budget = cfg.get("memory_budget_bytes")
    if series is not None and budget is not None:
        need = series * BYTES_PER_SERIES
        if need > budget:
            findings.append(
                (
                    "error",
                    f"state for {series} series needs ~{need} bytes "
                    f"> budget {budget}; add memory_limiter / shard",
                )
            )
    return findings


def _self_check():
    d = DeltaToCumulative(max_staleness_s=60)
    assert d.add("a", 5, now=0) == 5
    assert d.add("a", 7, now=10) == 12
    assert d.add("b", 1, now=1000) == 1 and d.series_count() == 1  # a evicted
    c = CumulativeToDelta(max_staleness_s=60)
    assert c.add("a", 100, now=0) is None
    assert c.add("a", 130, now=10) == 30
    assert c.add("a", 4, now=20) == 4  # reset
    assert (
        audit(
            {
                "processors": ["deltatocumulative"],
                "max_staleness_s": 300,
                "expected_series": 1000,
                "memory_budget_bytes": 10**7,
            }
        )
        == []
    )
    print("otel_temporality_conversion self-check ok")


if __name__ == "__main__":
    _self_check()
