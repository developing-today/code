#!/usr/bin/env python3
"""Partition-key cardinality + token-bucket burst guidelines (#25430).

For DynamoDB-like partitioned KV services the partition key decides
both spread and hot-partition risk:

- Cardinality must comfortably exceed the partition count, or whole
  partitions sit idle while others saturate.
- Skew matters more than the mean: a single key taking a large share
  of traffic is a hot partition no amount of capacity fixes.
- Burst admission (token bucket) must be sized from the refill rate
  and the tolerated burst duration, not guessed: capacity =
  refill_rate * burst_seconds, and a bucket that can admit more than
  the partition's sustained budget just moves the overload downstream.
"""

from __future__ import annotations

import json
import sys
from collections import Counter

HOT_KEY_SHARE = 0.10
MIN_CARDINALITY_PER_PARTITION = 10


def analyze_keys(keys: list, *, partitions: int) -> dict:
    if not keys:
        return {
            "cardinality": 0,
            "findings": [
                {
                    "severity": "error",
                    "code": "no-samples",
                    "message": "no partition-key samples supplied",
                }
            ],
        }
    counts = Counter(keys)
    cardinality = len(counts)
    total = len(keys)
    hottest, hot_count = counts.most_common(1)[0]
    hot_share = hot_count / total
    findings: list[dict] = []
    if cardinality < partitions * MIN_CARDINALITY_PER_PARTITION:
        findings.append(
            {
                "severity": "warning",
                "code": "low-cardinality",
                "message": f"cardinality {cardinality} < "
                f"{MIN_CARDINALITY_PER_PARTITION}x partitions "
                f"({partitions}); spread will be uneven",
            }
        )
    if hot_share > HOT_KEY_SHARE:
        findings.append(
            {
                "severity": "error",
                "code": "hot-partition-key",
                "message": f"key {hottest!r} takes {hot_share:.1%} of "
                "traffic; write-shard or salt this key",
            }
        )
    # Effective cardinality (inverse Simpson): 1/sum(p^2).  Far below
    # raw cardinality means skew dominates.
    effective = 1.0 / sum((c / total) ** 2 for c in counts.values())
    if effective < cardinality / 4:
        findings.append(
            {
                "severity": "warning",
                "code": "skewed-distribution",
                "message": f"effective cardinality {effective:.1f} << raw "
                f"{cardinality}; distribution is heavily skewed",
            }
        )
    return {
        "cardinality": cardinality,
        "effective_cardinality": round(effective, 2),
        "hottest_key": hottest,
        "hot_share": round(hot_share, 4),
        "findings": findings,
    }


class TokenBucket:
    """Burst admission: refill_rate tokens/s, capacity = burst budget."""

    def __init__(self, refill_per_second: float, burst_seconds: float):
        if refill_per_second <= 0 or burst_seconds <= 0:
            raise ValueError("refill and burst must be positive")
        self.rate = refill_per_second
        self.capacity = refill_per_second * burst_seconds
        self.tokens = self.capacity
        self._last = 0.0

    def admit(self, now: float, cost: float = 1.0) -> bool:
        elapsed = max(0.0, now - self._last)
        self._last = now
        self.tokens = min(self.capacity, self.tokens + elapsed * self.rate)
        if self.tokens >= cost:
            self.tokens -= cost
            return True
        return False


def check_bucket(
    *,
    refill_per_second: float,
    burst_seconds: float,
    partition_budget_per_second: float,
) -> list[dict]:
    findings = []
    if refill_per_second > partition_budget_per_second:
        findings.append(
            {
                "severity": "error",
                "code": "bucket-exceeds-partition-budget",
                "message": f"refill {refill_per_second}/s exceeds partition "
                f"budget {partition_budget_per_second}/s; the "
                "bucket admits sustained overload",
            }
        )
    if burst_seconds > 60:
        findings.append(
            {
                "severity": "warning",
                "code": "burst-window-long",
                "message": f"burst window {burst_seconds}s banks over a "
                "minute of traffic; downstream must absorb it",
            }
        )
    return findings


def main(argv: list[str]) -> int:
    keys = [f"user-{i % 500}" for i in range(5000)]
    result = analyze_keys(keys, partitions=16)
    print(json.dumps(result, indent=2, default=str))
    bucket = TokenBucket(100, 5)
    admitted = sum(bucket.admit(0.0) for _ in range(600))
    print(f"burst admitted at t=0: {admitted} (capacity 500)")
    bad = any(f["severity"] == "error" for f in result["findings"])
    return 1 if bad or admitted != 500 else 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
