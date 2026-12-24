#!/usr/bin/env python3
"""HTTP 408 Request Timeout client retry policy (#25960, RFC 9110 15.5.9).

A 408 means the server gave up waiting for the request; it may close
the connection.  Automatic retry is safe only when replaying cannot
apply the request twice: idempotent methods always qualify, other
methods only with an explicit idempotency key *and* a replayable
body.  ``Connection: close`` forces a fresh connection -- the timed
out connection must never be reused from the pool.
"""

from __future__ import annotations

from dataclasses import dataclass

IDEMPOTENT_METHODS = frozenset(
    {"GET", "HEAD", "PUT", "DELETE", "OPTIONS", "TRACE"}
)
MAX_RETRY_AFTER_SECONDS = 60


@dataclass(frozen=True)
class Request:
    method: str
    idempotency_key: str | None = None
    body_replayable: bool = True
    has_body: bool = False
    attempt: int = 1  # 1 = first try just failed


def parse_retry_after(value: str | None) -> int | None:
    """Delta-seconds form only, clamped; anything else is ignored."""
    if value is None:
        return None
    value = value.strip()
    if not value.isdigit():
        return None
    return min(int(value), MAX_RETRY_AFTER_SECONDS)


def _connection_close(headers: dict[str, str]) -> bool:
    for name, value in headers.items():
        if name.lower() == "connection":
            tokens = {t.strip().lower() for t in value.split(",")}
            return "close" in tokens
    return False


def retry_decision(
    status: int,
    headers: dict[str, str],
    request: Request,
    max_attempts: int = 3,
) -> dict:
    """Decide whether a failed request may be retried automatically."""
    fresh = _connection_close(headers)
    base = {"fresh_connection": fresh, "retry_after": None}
    if status != 408:
        return {**base, "action": "no-retry", "reason": f"status {status} is not 408"}
    if request.attempt >= max_attempts:
        return {**base, "action": "no-retry", "reason": "attempt budget exhausted"}
    if request.has_body and not request.body_replayable:
        return {**base, "action": "no-retry", "reason": "body cannot be replayed"}
    method = request.method.upper()
    if method not in IDEMPOTENT_METHODS:
        key = (request.idempotency_key or "").strip()
        if not key:
            return {
                **base,
                "action": "no-retry",
                "reason": f"{method} is not idempotent and has no idempotency key",
            }
    retry_after = None
    for name, value in headers.items():
        if name.lower() == "retry-after":
            retry_after = parse_retry_after(value)
    return {
        "action": "retry",
        # A 408 connection is suspect even without an explicit close:
        # the server timed out reading, so stream state is unknown.
        "fresh_connection": True,
        "retry_after": retry_after,
        "reason": "idempotent or key-guarded replay after 408",
    }
