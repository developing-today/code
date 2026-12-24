#!/usr/bin/env python3
"""Guard core for #14048: dead push endpoints must be pruned, not retried.

Names: an endpoint that answered 404/410 still in the send list, transient
failures retried past the bound or without backoff, a subscription whose
VAPID key no longer matches the sender key, and a subscription older than
the refresh horizon with no refresh recorded.
"""

from __future__ import annotations

MAX_TRANSIENT_RETRIES = 5
MAX_SUBSCRIPTION_AGE_DAYS = 90


def evaluate(subscriptions: list[dict], sender_vapid_key: str) -> list[str]:
    findings: list[str] = []
    for s in subscriptions:
        ep = s.get("endpoint", "<missing>")
        status = s.get("last_status")
        if status in (404, 410) and s.get("in_send_list", True):
            findings.append(
                f"endpoint {ep} answered {status} but is still in send list"
            )
        retries = s.get("transient_retries", 0)
        if retries > MAX_TRANSIENT_RETRIES:
            findings.append(
                f"endpoint {ep} transient retries {retries} exceed bound {MAX_TRANSIENT_RETRIES}"
            )
        if retries > 0 and not s.get("backoff_applied"):
            findings.append(f"endpoint {ep} retried without backoff")
        if s.get("vapid_key") and s["vapid_key"] != sender_vapid_key:
            findings.append(f"endpoint {ep} VAPID key mismatch with sender")
        age = s.get("age_days", 0)
        if age > MAX_SUBSCRIPTION_AGE_DAYS and not s.get("refreshed"):
            findings.append(f"endpoint {ep} subscription {age}d old without refresh")
    return findings


def self_check() -> None:
    ok = [
        {
            "endpoint": "https://push.example/a",
            "last_status": 201,
            "transient_retries": 1,
            "backoff_applied": True,
            "vapid_key": "K",
            "age_days": 3,
        }
    ]
    assert evaluate(ok, "K") == []
    assert evaluate([{"endpoint": "e", "last_status": 410}], "K")
    print("push_endpoint_pruning_guard self-check OK")


if __name__ == "__main__":
    self_check()
