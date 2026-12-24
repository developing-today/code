#!/usr/bin/env python3
"""Reverse-proxy gateway error classification and retry gating (#25884).

RFC 9110 section 15.6: 502 Bad Gateway means the gateway received an
invalid response from the upstream; 504 Gateway Timeout means it did
not receive a timely response.  Conflating them hides whether the
upstream is broken (502: malformed/truncated bytes, reset, DNS or TLS
failure before a valid response) or merely slow (504: connect or read
deadline expired with no complete response).

Automatic retries of a failed gateway attempt are only safe for
RFC 9110 idempotent methods, or when the request carries an explicit
idempotency key the upstream can deduplicate on.  A retry is also
never safe once any part of a response has been sent to the client.
"""

from __future__ import annotations

IDEMPOTENT_METHODS = frozenset(
    {"GET", "HEAD", "PUT", "DELETE", "OPTIONS", "TRACE"}
)
SAFE_METHODS = frozenset({"GET", "HEAD", "OPTIONS", "TRACE"})

# Failure kinds that mean "invalid response" -> 502.
_BAD_GATEWAY_KINDS = frozenset(
    {
        "malformed_response",
        "truncated_response",
        "invalid_status_line",
        "invalid_headers",
        "connection_reset",
        "connection_closed_early",
        "dns_failure",
        "tls_handshake_failure",
        "upstream_refused",
    }
)
# Failure kinds that mean "no timely response" -> 504.
_GATEWAY_TIMEOUT_KINDS = frozenset(
    {
        "read_deadline_expired",
        "connect_deadline_expired",
        "response_header_timeout",
        "upstream_slow",
    }
)

RETRYABLE_GATEWAY_STATUSES = frozenset({502, 504})


def classify_upstream_failure(kind: str) -> int:
    """Map an upstream failure kind to 502 or 504.

    Unknown kinds raise ValueError: silently defaulting an unrecognised
    failure to either status is exactly the conflation this guards.
    """
    normalized = kind.strip().lower()
    if normalized in _BAD_GATEWAY_KINDS:
        return 502
    if normalized in _GATEWAY_TIMEOUT_KINDS:
        return 504
    raise ValueError(f"unknown upstream failure kind: {kind!r}")


def is_idempotent_method(method: str) -> bool:
    return method.strip().upper() in IDEMPOTENT_METHODS


def retry_allowed(
    method: str,
    status: int,
    *,
    idempotency_key: str | None = None,
    attempt: int = 1,
    max_attempts: int = 3,
    response_started: bool = False,
) -> tuple[bool, str]:
    """Decide whether a gateway failure may be retried automatically."""
    if status not in RETRYABLE_GATEWAY_STATUSES:
        return False, f"status {status} is not a retryable gateway error"
    if response_started:
        return False, "response already started; retry would corrupt it"
    if max_attempts < 1:
        return False, "max_attempts must be at least 1"
    if attempt >= max_attempts:
        return False, f"attempt {attempt} reached max_attempts {max_attempts}"
    if is_idempotent_method(method):
        return True, f"{method.strip().upper()} is idempotent (RFC 9110)"
    if idempotency_key is not None and idempotency_key.strip():
        return True, "explicit idempotency key present"
    return (
        False,
        f"{method.strip().upper()} is not idempotent and no "
        "idempotency key was supplied",
    )


def validate_retry_policy(policy: dict) -> list[dict]:
    """Audit a proxy retry-policy mapping; returns finding dicts."""
    findings: list[dict] = []

    def add(severity: str, code: str, message: str) -> None:
        findings.append(
            {"severity": severity, "code": code, "message": message}
        )

    statuses = policy.get("retry_statuses", [])
    for status in statuses:
        if status not in RETRYABLE_GATEWAY_STATUSES:
            add(
                "warning",
                "non-gateway-retry-status",
                f"retry_statuses includes {status}; only 502/504 are "
                "gateway errors this policy classifies",
            )
    if policy.get("retry_non_idempotent_without_key"):
        add(
            "error",
            "unsafe-retry",
            "policy retries non-idempotent methods without requiring "
            "an idempotency key",
        )
    if not policy.get("distinguish_502_504", True):
        add(
            "error",
            "conflated-gateway-errors",
            "policy does not distinguish 502 (invalid upstream "
            "response) from 504 (upstream deadline expired)",
        )
    max_attempts = policy.get("max_attempts", 3)
    if not isinstance(max_attempts, int) or max_attempts < 1:
        add("error", "bad-max-attempts", "max_attempts must be >= 1")
    elif max_attempts > 5:
        add(
            "warning",
            "high-max-attempts",
            f"max_attempts {max_attempts} risks retry amplification",
        )
    return findings


def main() -> int:
    print("http-gateway-error-policy ok")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
