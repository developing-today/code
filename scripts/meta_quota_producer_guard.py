#!/usr/bin/env python3
"""Meta quota-producer guard (#12200).

The watchdog incident was "meta quota producer failing (unknown)":
a producer failure must carry a named kind, a heartbeat, and a
last-success age; repeats escalate; consumers degrade explicitly
instead of reading stale quota as fresh. Live wiring stays with
the umbrella.
"""

from __future__ import annotations
from dataclasses import dataclass

MAX_LAST_SUCCESS_AGE_HOURS = 6.0
ESCALATE_AFTER_FAILURES = 3
FAILURE_KINDS = {"auth", "rate-limit", "network", "parse", "upstream", "account-check"}


@dataclass(frozen=True)
class QuotaProducer:
    producer: str
    last_success_age_hours: float = 0.5
    consecutive_failures: int = 0
    failure_kind: str = ""
    escalated: bool = False
    consumer_degraded: bool = False
    reported_healthy: bool = True


def validate(items) -> list:
    f = []
    seen = set()
    for r in items:
        p = f"{r.producer}:"
        if r.producer in seen:
            f.append(f"{p} duplicate producer record")
        seen.add(r.producer)
        if r.last_success_age_hours < 0:
            f.append(f"{p} last-success age cannot be negative")
        failing = r.consecutive_failures > 0
        if failing and r.failure_kind not in FAILURE_KINDS:
            f.append(
                f"{p} producer failing with unnamed/unknown failure kind {r.failure_kind!r}"
            )
        if r.consecutive_failures >= ESCALATE_AFTER_FAILURES and not r.escalated:
            f.append(
                f"{p} {r.consecutive_failures} consecutive failures without escalation"
            )
        if (
            r.last_success_age_hours > MAX_LAST_SUCCESS_AGE_HOURS
            and not r.consumer_degraded
        ):
            f.append(
                f"{p} last success {r.last_success_age_hours}h ago over {MAX_LAST_SUCCESS_AGE_HOURS}h bound, consumers not degraded"
            )
        if r.last_success_age_hours > MAX_LAST_SUCCESS_AGE_HOURS and r.reported_healthy:
            f.append(f"{p} reported healthy with stale quota production")
        if (
            failing
            and r.reported_healthy
            and r.consecutive_failures >= ESCALATE_AFTER_FAILURES
        ):
            f.append(f"{p} reported healthy while producer failure is escalated")
    return f


def _self_check():
    assert validate([QuotaProducer("meta-quota")]) == []
    assert validate(
        [
            QuotaProducer(
                "meta-quota",
                consecutive_failures=4,
                failure_kind="unknown",
                reported_healthy=False,
            )
        ]
    )
    print("meta_quota_producer_guard self-check OK")


if __name__ == "__main__":
    _self_check()
