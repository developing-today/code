#!/usr/bin/env python3
"""Kubernetes TokenReview audience-intersection enforcement (#25952).

A TokenReview response is not an authentication decision by itself.
When the caller supplies ``spec.audiences``, the apiserver reports
the audiences the token is actually valid for in
``status.audiences``; the caller must reject the token unless that
set intersects the audiences it asked for.  Accepting any
``authenticated: true`` response lets a token minted for a
different audience (another service, another cluster component)
authenticate here -- the classic confused-deputy shape.

The webhook authenticator cache is the other half: caching a
TokenReview result for a TTL trades apiserver load against
revocation latency, because a revoked token keeps authenticating
until its cache entry expires.  The TTL must therefore be bounded
by the revocation SLO, not picked for load alone.
"""

from __future__ import annotations

import sys


def _clean(values) -> set[str]:
    return {v.strip() for v in (values or []) if isinstance(v, str) and v.strip()}


def enforce(spec_audiences, status: dict) -> tuple[bool, str]:
    """Decide a TokenReview ``status`` against requested audiences.

    Returns ``(accepted, reason)``.  Rejection is the default: every
    path that is not a positive authentication for an intersecting
    audience rejects, with the reason naming the failed check.
    """
    status = status or {}
    if status.get("error"):
        return False, f"tokenreview error: {status['error']}"
    if not status.get("authenticated"):
        return False, "status.authenticated is not true"
    user = status.get("user") or {}
    if not (user.get("username") or "").strip():
        return False, "authenticated status carries no username"
    requested = _clean(spec_audiences)
    if requested:
        granted = _clean(status.get("audiences"))
        if not granted:
            return False, (
                "spec.audiences supplied but status.audiences "
                "is empty; intersection cannot be established"
            )
        if not (requested & granted):
            return False, (
                f"audience mismatch: requested {sorted(requested)}, "
                f"token valid for {sorted(granted)}"
            )
        return True, f"audience intersection {sorted(requested & granted)}"
    return True, "authenticated; no spec.audiences constraint to enforce"


def evaluate_cache_ttl(
    ttl_seconds: float, *, revocation_slo_seconds: float, max_ttl_seconds: float = 300.0
) -> list[str]:
    """Findings for a webhook-authenticator cache TTL choice.

    A cached positive result outlives revocation by up to the TTL,
    so the TTL is a revocation-latency budget.  Zero disables the
    cache (every request hits the apiserver); an unbounded or
    SLO-exceeding TTL silently extends revoked-token lifetime.
    """
    findings: list[str] = []
    if ttl_seconds < 0:
        return ["cache TTL cannot be negative"]
    if revocation_slo_seconds <= 0:
        return ["revocation SLO must be positive to bound the cache TTL"]
    if ttl_seconds == 0:
        findings.append(
            "cache disabled: every authentication hits the "
            "apiserver (load/latency cost, no revocation window)"
        )
    if ttl_seconds > revocation_slo_seconds:
        findings.append(
            f"cache TTL {ttl_seconds:g}s exceeds revocation SLO "
            f"{revocation_slo_seconds:g}s: a revoked token can keep "
            "authenticating for the difference"
        )
    if ttl_seconds > max_ttl_seconds:
        findings.append(
            f"cache TTL {ttl_seconds:g}s exceeds the {max_ttl_seconds:g}s "
            "ceiling for webhook authenticator caches"
        )
    return findings


def main() -> int:
    ok, _ = enforce(
        ["api"],
        {
            "authenticated": True,
            "user": {"username": "system:serviceaccount:ns:sa"},
            "audiences": ["api", "other"],
        },
    )
    bad, _ = enforce(
        ["api"],
        {"authenticated": True, "user": {"username": "sa"}, "audiences": ["other"]},
    )
    findings = evaluate_cache_ttl(60, revocation_slo_seconds=120)
    print(
        f"k8s_tokenreview_audiences: intersect_accepted={ok} "
        f"mismatch_accepted={bad} ttl_findings={findings}"
    )
    return 0 if ok and not bad and not findings else 1


if __name__ == "__main__":
    sys.exit(main())
