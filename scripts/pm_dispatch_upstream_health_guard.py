#!/usr/bin/env python3
"""Guard: pm-dispatch upstream 502 health (#6992).

POST /v1/sessions and /v1/tasks answering 502 kills the daily upstream
sync. This guard bounds retry behaviour, requires a circuit breaker,
and names sync-dead duration instead of retrying forever.
"""

import sys

MAX_RETRIES = 3
MAX_SYNC_DEAD_S = 86400


def evaluate(record):
    findings = []
    if record.get("status") == 502 and not record.get("classified_upstream"):
        findings.append("pm-dispatch 502 not classified as upstream failure")
    retries = record.get("retries", 0)
    if retries > MAX_RETRIES:
        findings.append(f"pm-dispatch retries {retries} > {MAX_RETRIES}")
    if record.get("status") == 502 and not record.get("circuit_breaker_open"):
        if retries >= MAX_RETRIES:
            findings.append("retry budget exhausted but circuit breaker closed")
    dead = record.get("sync_dead_s")
    if dead is not None and dead > MAX_SYNC_DEAD_S and not record.get("alerted"):
        findings.append(f"upstream sync dead {dead}s without alert")
    if record.get("retry_after_ignored"):
        findings.append("Retry-After header ignored on pm-dispatch retry")
    if record.get("status") == 502 and record.get("reported_healthy"):
        findings.append("pm-dispatch reported healthy while answering 502")
    return findings


def _self_check():
    assert evaluate({"status": 200, "retries": 0}) == []
    assert evaluate({"status": 502, "retries": 9}) != []
    print("pm_dispatch_upstream_health_guard self-check OK")


if __name__ == "__main__":
    _self_check()
    sys.exit(0)
