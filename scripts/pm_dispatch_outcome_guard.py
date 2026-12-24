#!/usr/bin/env python3
"""pm-dispatch outcome classification guard (#6992).

POST /v1/sessions and /v1/tasks have answered HTTP 502 since 2026-11-04,
with the observed sequence 502 x3 then 401 as the OIDC token expires
between retries. That sequence is an upstream outage, not a repo defect,
and must not be re-filed as a fresh main-CI failure each pass. This guard
pins the classification: bounded retries on gateway errors, 401-after-502
named as token expiry during an upstream outage, other 4xx named as a
request defect, and no duplicate session launch without an idempotency
key.
"""

import sys

RETRYABLE = {502, 503, 504}
MAX_ATTEMPTS = 3


def classify(attempts, *, idempotency_key=None):
    """Classify one dispatch attempt sequence.

    attempts: list of HTTP status codes in order (0 = transport failure).
    Returns (verdict, findings). Verdicts: ok, upstream-blocked,
    request-defect, contract-violation.
    """
    out = []
    if not attempts:
        return "contract-violation", ["no attempts recorded"]
    if len(attempts) > MAX_ATTEMPTS:
        out.append(f"{len(attempts)} attempts exceeds the {MAX_ATTEMPTS}-attempt bound")
    if attempts[-1] in (200, 201):
        if any(a in RETRYABLE for a in attempts[:-1]) and not idempotency_key:
            out.append(
                "retried launch succeeded without an idempotency key: duplicate session risk"
            )
        return ("contract-violation" if out else "ok"), out
    if any(a in RETRYABLE or a == 0 for a in attempts):
        if attempts[-1] == 401:
            out.append(
                "401 after gateway errors: OIDC token expired during upstream outage, not a repo defect"
            )
        return (
            "contract-violation" if len(attempts) > MAX_ATTEMPTS else "upstream-blocked"
        ), out
    if 400 <= attempts[-1] < 500:
        out.append(
            f"HTTP {attempts[-1]} with no gateway error: request defect, fix the caller"
        )
        return "request-defect", out
    out.append(f"unclassified terminal status {attempts[-1]}")
    return "contract-violation", out


def self_check():
    assert classify([201])[0] == "ok"
    assert classify([502, 502, 502])[0] == "upstream-blocked"
    verdict, notes = classify([502, 502, 401])
    assert verdict == "upstream-blocked" and "token expired" in notes[0]
    assert classify([422])[0] == "request-defect"
    assert classify([502, 502, 502, 502])[0] == "contract-violation"
    print("pm_dispatch_outcome_guard self-check PASS")


if __name__ == "__main__":
    self_check()
    sys.exit(0)
