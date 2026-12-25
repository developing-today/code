#!/usr/bin/env python3
"""HTTP 421 vs 422 retry-handling guard (#25865).

RFC 9110 sections 15.5.20/15.5.21: 421 Misdirected Request means
the request was not processed by the intended origin, so the
client MAY retry it on a fresh connection (bounded); 422
Unprocessable Content is a semantic validation failure of a
well-formed request and is not retryable unchanged, and must stay
distinct from 400 Bad Request (syntax). Retrying 421 on the same
connection, retrying 422 at all, or collapsing 422 into 400 are
findings. Pure core; live clients stay with the umbrella.
"""

from __future__ import annotations
from dataclasses import dataclass

MAX_421_RETRIES = 2


@dataclass(frozen=True)
class Attempt:
    client: str
    status: int = 421
    retried: bool = True
    fresh_connection: bool = True
    retry_count: int = 1
    surfaced_as: str = "misdirected"  # misdirected|validation|bad-request
    request_changed: bool = False


def decide(status: int, retry_count: int) -> str:
    """Canonical handling: retry-fresh | surface-validation |
    surface-bad-request | surface-other."""
    if status == 421:
        return "retry-fresh" if retry_count < MAX_421_RETRIES else "surface-other"
    if status == 422:
        return "surface-validation"
    if status == 400:
        return "surface-bad-request"
    return "surface-other"


def validate(items) -> list:
    f = []
    for it in items:
        p = f"{it.client}:"
        if it.retry_count < 0:
            f.append(f"{p} retry count cannot be negative")
            continue
        if it.status == 421:
            if it.retried and not it.fresh_connection:
                f.append(
                    f"{p} 421 retried on the same connection; "
                    f"retry requires a fresh connection"
                )
            if it.retry_count > MAX_421_RETRIES:
                f.append(
                    f"{p} 421 retried {it.retry_count} times, "
                    f"bound is {MAX_421_RETRIES}"
                )
            if it.surfaced_as == "validation":
                f.append(
                    f"{p} 421 surfaced as a validation error; "
                    f"the request was never processed"
                )
        elif it.status == 422:
            if it.retried and not it.request_changed:
                f.append(
                    f"{p} 422 retried with an unchanged request; "
                    f"semantic failures are not retryable"
                )
            if it.surfaced_as == "bad-request":
                f.append(
                    f"{p} 422 collapsed into 400 Bad Request; "
                    f"syntax and semantics stay distinct"
                )
            if it.surfaced_as == "misdirected":
                f.append(f"{p} 422 surfaced as misdirected; it is a validation failure")
        elif it.status == 400:
            if it.surfaced_as == "validation":
                f.append(
                    f"{p} 400 surfaced as 422-style validation; syntax errors stay 400"
                )
    return f


def _sound():
    return Attempt("h2-client")


def _self_check():
    assert validate([_sound()]) == []
    assert decide(421, 0) == "retry-fresh"
    assert decide(421, MAX_421_RETRIES) == "surface-other"
    assert decide(422, 0) == "surface-validation"
    assert validate([Attempt("h2-client", fresh_connection=False)])
    assert validate([Attempt("h2-client", status=422, surfaced_as="validation")])
    print("http_421_422_retry_guard self-check OK")


if __name__ == "__main__":
    _self_check()
