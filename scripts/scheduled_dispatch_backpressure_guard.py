#!/usr/bin/env python3
"""Scheduled-dispatch backpressure guard (#19567).

When the laptop dispatch stack saturates (session cap reached, queue
broker enqueue failing), scheduled launches must back off and shed load
loudly instead of piling on or dropping silently. This guard names:
launching at/over the session cap, enqueue failures retried without
backoff (or with a token backoff), silent drops, and retries with no
jitter that thundering-herd the broker.
"""

MIN_BACKOFF_SECONDS = 30


def evaluate(snap):
    findings = []
    active = snap.get("active_sessions")
    cap = snap.get("session_cap")
    if active is None or cap is None:
        findings.append("saturation-unknown")
    elif snap.get("launching") and active >= cap:
        findings.append("launching-at-cap")
    failures = snap.get("enqueue_failures", 0)
    backoff = snap.get("backoff_seconds")
    if failures and backoff is None:
        findings.append("enqueue-failure-no-backoff")
    elif failures and backoff is not None and backoff < MIN_BACKOFF_SECONDS:
        findings.append("backoff-too-short")
    if failures and not snap.get("retry_jitter"):
        findings.append("retry-without-jitter")
    if snap.get("dropped_silently"):
        findings.append("silent-drop")
    if snap.get("shed_without_signal"):
        findings.append("shed-without-signal")
    return findings


def _self_check():
    ok = {
        "active_sessions": 10,
        "session_cap": 200,
        "launching": True,
        "enqueue_failures": 0,
    }
    assert evaluate(ok) == []
    assert "launching-at-cap" in evaluate(dict(ok, active_sessions=200))
    print("scheduled_dispatch_backpressure_guard self-check OK")


if __name__ == "__main__":
    _self_check()
