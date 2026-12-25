#!/usr/bin/env python3
"""Strict Accept / Vary content-negotiation contract (#25928).

Two failure shapes poison negotiated endpoints.  First, status
confusion: when no available representation matches the request's
``Accept``, strict negotiation answers ``406 Not Acceptable``
(listing what *is* available); ``415 Unsupported Media Type`` is
about the request body's ``Content-Type`` and misreports the
problem.  Second, cache poisoning: a negotiated response stored by
a shared cache without ``Vary: Accept`` is replayed to clients
that asked for a different representation.

Negotiation itself follows RFC 9110: q-values order preference,
``q=0`` excludes a type outright, and the most specific matching
range (exact > ``type/*`` > ``*/*``) determines a type's quality.
"""

from __future__ import annotations

import sys


def parse_accept(header: str | None) -> list[tuple[str, float]]:
    """Parse an Accept header into (media-range, q) pairs.

    Absent/empty Accept means ``*/*`` (anything is acceptable).
    Malformed q-values are treated as q=0 for that range rather
    than silently upgraded -- a range we cannot parse must not
    become the most preferred one.
    """
    if not header or not header.strip():
        return [("*/*", 1.0)]
    ranges: list[tuple[str, float]] = []
    for part in header.split(","):
        part = part.strip()
        if not part:
            continue
        pieces = [p.strip() for p in part.split(";")]
        media = pieces[0].lower()
        q = 1.0
        for param in pieces[1:]:
            if param.startswith("q="):
                try:
                    q = float(param[2:])
                except ValueError:
                    q = 0.0
                q = min(max(q, 0.0), 1.0)
        if "/" in media:
            ranges.append((media, q))
    return ranges or [("*/*", 1.0)]


def _quality(media_type: str, ranges: list[tuple[str, float]]) -> float:
    """Quality of one concrete type: most specific match wins."""
    media_type = media_type.lower()
    type_part = media_type.split("/", 1)[0]
    best_specificity = -1
    best_q = 0.0
    for media_range, q in ranges:
        if media_range == media_type:
            specificity = 2
        elif media_range == f"{type_part}/*":
            specificity = 1
        elif media_range == "*/*":
            specificity = 0
        else:
            continue
        if specificity > best_specificity:
            best_specificity, best_q = specificity, q
    return best_q if best_specificity >= 0 else 0.0


def negotiate(
    accept_header: str | None, available: list[str], *, strict: bool = True
) -> tuple[str | None, int]:
    """Pick a representation.  Returns (media_type, status).

    Strict: no acceptable type -> (None, 406).  Non-strict falls
    back to the server's first available type with 200.  Ties in q
    break toward the server's order in ``available``.
    """
    ranges = parse_accept(accept_header)
    best: str | None = None
    best_q = 0.0
    for candidate in available:
        q = _quality(candidate, ranges)
        if q > best_q:
            best, best_q = candidate, q
    if best is not None:
        return best, 200
    if strict:
        return None, 406
    return (available[0] if available else None), 200


def validate_response(
    *,
    negotiated: bool,
    status: int,
    headers: dict,
    available: list[str],
    strict: bool = True,
    shared_cache: bool = True,
) -> list[str]:
    """Contract findings for one negotiated-endpoint response."""
    findings: list[str] = []
    lowered = {k.lower(): v for k, v in (headers or {}).items()}
    vary = [t.strip().lower() for t in lowered.get("vary", "").split(",") if t.strip()]
    if negotiated and "accept" not in vary and "*" not in vary:
        findings.append(
            "negotiated response lacks Vary: Accept"
            + (
                "; a shared cache will replay it to clients that "
                "asked for another representation"
                if shared_cache
                else ""
            )
        )
    if status == 415 and negotiated:
        findings.append(
            "415 Unsupported Media Type misreports an Accept mismatch; "
            "strict negotiation answers 406 Not Acceptable (415 is for "
            "the request body's Content-Type)"
        )
    if status == 406:
        listed = lowered.get("x-available-representations", "")
        body_hint = lowered.get("content-type", "")
        if not listed and not body_hint:
            findings.append(
                f"406 response does not advertise available representations {available}"
            )
        elif listed:
            missing = [a for a in available if a.lower() not in listed.lower()]
            if missing:
                findings.append(f"406 available-representations omits {missing}")
    if strict and status == 200 and negotiated and not available:
        findings.append(
            "strict negotiation returned 200 with no available representations"
        )
    return findings


def main() -> int:
    picked, status = negotiate(
        "text/html, application/json;q=0.9", ["application/json", "text/html"]
    )
    findings = validate_response(
        negotiated=True,
        status=200,
        headers={"Vary": "Accept"},
        available=["application/json", "text/html"],
    )
    print(
        f"http_accept_vary_contract: picked={picked} status={status} "
        f"findings={findings}"
    )
    return 0 if picked == "text/html" and status == 200 and not findings else 1


if __name__ == "__main__":
    sys.exit(main())
