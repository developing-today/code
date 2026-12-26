#!/usr/bin/env python3
"""409 Conflict / 410 Gone response policy (#25821).

RFC 9110: a failed If-Match precondition is 412 Precondition
Failed, not 409; 409 Conflict is for a request that conflicts with
the current state of the target resource (domain-state clash) and
must carry structured problem details so the client can resolve it
-- and no Retry-After, because retrying the identical request
against unchanged state will conflict again (Retry-After belongs to
transient backpressure: 429/503). 410 Gone is restricted to
resources that are permanently retired and will not return; it is
heuristically cacheable, so a 410 without an explicit Cache-Control
can be pinned by caches far beyond intent, and a merely-moved or
temporarily-removed resource must be 404 (or 301/308), never 410.
"""

import sys

__all__ = ["expected_status", "validate_response", "audit_handlers", "PROBLEM_JSON"]

PROBLEM_JSON = "application/problem+json"

_KIND_STATUS = {
    "if_match_failed": 412,
    "if_unmodified_since_failed": 412,
    "domain_conflict": 409,
    "version_conflict": 409,
    "permanently_retired": 410,
    "not_found": 404,
    "temporarily_removed": 404,
    "moved_permanently": 308,
}


def expected_status(kind):
    """Status a handler must emit for a failure kind."""
    try:
        return _KIND_STATUS[kind]
    except KeyError:
        raise ValueError(f"unknown failure kind: {kind!r}") from None


def _headers(resp):
    return {str(k).lower(): str(v) for k, v in (resp.get("headers") or {}).items()}


def validate_response(resp):
    """Findings for one handler response description.

    resp keys: kind, status, headers, body (problem dict or None),
    permanently_retired (bool, for 410), authenticated (bool).
    """
    findings = []
    kind = resp.get("kind")
    status = resp.get("status")
    headers = _headers(resp)
    body = resp.get("body") or {}
    if kind in _KIND_STATUS and status != _KIND_STATUS[kind]:
        findings.append(f"{kind} must emit {_KIND_STATUS[kind]}, got {status}")
    if status == 409:
        ctype = headers.get("content-type", "").split(";")[0].strip()
        if ctype != PROBLEM_JSON:
            findings.append(f"409 must use {PROBLEM_JSON}, got {ctype or 'none'}")
        if body.get("status") != 409:
            findings.append("409 problem body status must be 409")
        if not body.get("title") or not body.get("detail"):
            findings.append("409 problem body needs title and detail")
        if not (
            body.get("conflicting_fields")
            or body.get("current_version") is not None
            or body.get("conflict")
        ):
            findings.append(
                "409 problem body needs structured conflict details "
                "(conflicting_fields / current_version / conflict)"
            )
        if "retry-after" in headers:
            findings.append(
                "409 must not carry Retry-After: identical retry "
                "against unchanged state conflicts again"
            )
    if status == 412 and "retry-after" in headers:
        findings.append("412 must not carry Retry-After")
    if status == 410:
        if kind != "permanently_retired" or not resp.get("permanently_retired"):
            findings.append(
                "410 is restricted to permanently retired endpoints; "
                "temporary removal or unknown resources are 404"
            )
        if "cache-control" not in headers:
            findings.append(
                "410 is heuristically cacheable: explicit "
                "Cache-Control is required so caches do not pin it "
                "beyond intent"
            )
        else:
            cc = headers["cache-control"].lower()
            if (
                resp.get("authenticated")
                and "private" not in cc
                and "no-store" not in cc
            ):
                findings.append(
                    "authenticated 410 must be Cache-Control: private "
                    "or no-store, never shared-cacheable"
                )
            if "immutable" in cc and "max-age" not in cc:
                findings.append("410 immutable without max-age is meaningless")
        if "retry-after" in headers:
            findings.append(
                "410 must not carry Retry-After: the resource will not return"
            )
        if body and body.get("status") not in (None, 410):
            findings.append("410 problem body status must be 410")
    if status in (404,) and resp.get("permanently_retired"):
        findings.append(
            "permanently retired endpoint should be 410, not 404, "
            "so clients stop retrying and links can be purged"
        )
    return findings


def audit_handlers(handlers):
    """Findings across handler response descriptions, name-prefixed."""
    out = []
    for h in handlers:
        for f in validate_response(h):
            out.append(f"{h.get('name', '?')}: {f}")
    return out


def _self_check():
    good409 = {
        "kind": "domain_conflict",
        "status": 409,
        "headers": {"Content-Type": PROBLEM_JSON},
        "body": {
            "status": 409,
            "title": "Conflict",
            "detail": "version moved",
            "current_version": 7,
        },
    }
    assert validate_response(good409) == []
    assert validate_response(
        dict(good409, headers={"Content-Type": PROBLEM_JSON, "Retry-After": "5"})
    )
    assert expected_status("if_match_failed") == 412
    good410 = {
        "kind": "permanently_retired",
        "status": 410,
        "permanently_retired": True,
        "headers": {"Cache-Control": "public, max-age=86400"},
    }
    assert validate_response(good410) == []
    print("http_conflict_gone_policy self-check ok")


if __name__ == "__main__":
    _self_check()
    sys.exit(0)
