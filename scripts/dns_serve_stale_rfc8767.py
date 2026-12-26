#!/usr/bin/env python3
"""DNS serve-stale timer policy, RFC 8767 (#27141).

Serve-stale lets a resolver answer from expired cache while upstream
refresh fails -- with bounded timers so stale data cannot live
forever: a short client-response timeout before falling back to
stale, a failure-recheck interval so a dead upstream is not hammered
(or, worse, never retried), a hard maximum stale age, and a small
TTL on stale replies. ACME/CA validation paths must bypass
serve-stale entirely: a stale TXT/A answer during domain validation
is a misissuance vector, not a resilience feature.
"""

import sys

# RFC 8767-aligned defaults (BIND/Unbound naming in comments):
# stale-answer-client-timeout / serve-expired-client-timeout,
# stale-refresh-time, stale-answer-ttl / serve-expired-ttl,
# serve-expired-reply-ttl.
DEFAULTS = {
    "client_timeout_ms": 1800,
    "failure_recheck_s": 30,
    "max_stale_s": 86400,  # one day
    "stale_reply_ttl_s": 30,
}

# Purposes that must never receive stale answers.
BYPASS_PURPOSES = frozenset(
    {
        "acme",
        "ca-validation",
        "certificate-validation",
        "domain-validation",
        "dnssec-validation",
    }
)


def _int_field(cfg, name):
    value = cfg.get(name, DEFAULTS[name])
    if isinstance(value, bool) or not isinstance(value, int):
        raise ValueError(f"{name} must be an integer")
    return value


def validate_config(cfg):
    """Validate a serve-stale timer config. Returns error strings."""
    errors = []
    try:
        client_ms = _int_field(cfg, "client_timeout_ms")
        recheck = _int_field(cfg, "failure_recheck_s")
        max_stale = _int_field(cfg, "max_stale_s")
        reply_ttl = _int_field(cfg, "stale_reply_ttl_s")
    except ValueError as exc:
        return [str(exc)]
    if not 100 <= client_ms <= 5000:
        errors.append(
            f"client_timeout_ms {client_ms} outside [100, 5000]: too "
            "small stampedes upstream, too large defeats serve-stale"
        )
    if not 1 <= recheck <= 300:
        errors.append(
            f"failure_recheck_s {recheck} outside [1, 300]: a failed "
            "refresh must be retried, but not in a hot loop"
        )
    if not 60 <= max_stale <= 7 * 86400:
        errors.append(
            f"max_stale_s {max_stale} outside [60, {7 * 86400}]: stale "
            "data needs a hard cap (RFC 8767 recommends a day)"
        )
    if max_stale <= recheck:
        errors.append("max_stale_s must exceed failure_recheck_s")
    if not 1 <= reply_ttl <= 300:
        errors.append(
            f"stale_reply_ttl_s {reply_ttl} outside [1, 300]: stale "
            "replies must not be re-cached downstream for long"
        )
    if reply_ttl >= max_stale:
        errors.append("stale_reply_ttl_s must be below max_stale_s")
    if cfg.get("reset_ttl_on_serve"):
        errors.append(
            "resetting the TTL when serving stale lets records live "
            "forever; the stale clock must keep running"
        )
    return errors


def decide(age_s, refresh_failed, purpose="general", cfg=None):
    """Decide whether a stale record may be served.

    Returns (serve: bool, reply_ttl_s: int, reason: str).
    """
    cfg = cfg or {}
    errors = validate_config(cfg)
    if errors:
        return False, 0, f"invalid serve-stale config: {errors[0]}"
    if purpose in BYPASS_PURPOSES:
        return (
            False,
            0,
            (
                f"{purpose} must bypass serve-stale caches and resolve "
                "fresh (stale answers are a validation bypass)"
            ),
        )
    if not refresh_failed:
        return False, 0, "upstream refresh has not failed; resolve fresh"
    max_stale = cfg.get("max_stale_s", DEFAULTS["max_stale_s"])
    reply_ttl = cfg.get("stale_reply_ttl_s", DEFAULTS["stale_reply_ttl_s"])
    if age_s < 0:
        return False, 0, "record is not stale yet"
    if age_s > max_stale:
        return False, 0, (f"record age {age_s}s exceeds max stale cap {max_stale}s")
    remaining = max_stale - age_s
    return (
        True,
        min(reply_ttl, remaining),
        ("serving stale within RFC 8767 bounds while refresh fails"),
    )


def audit_paths(paths):
    """Audit resolution paths for serve-stale misuse.

    Each path: {'name', 'purpose', 'uses_serve_stale_cache': bool}.
    Returns {name: errors} for paths that must bypass but do not.
    """
    findings = {}
    for path in paths:
        errors = []
        if path.get("purpose") in BYPASS_PURPOSES and path.get(
            "uses_serve_stale_cache"
        ):
            errors.append(
                f"{path['purpose']} path {path['name']!r} reads a "
                "serve-stale cache; ACME/CA validation must resolve "
                "fresh with serve-stale bypassed"
            )
        if errors:
            findings[path["name"]] = errors
    return findings


def _self_check():
    assert validate_config({}) == []
    assert validate_config({"max_stale_s": 30 * 86400})
    assert validate_config({"reset_ttl_on_serve": True})
    serve, ttl, _ = decide(3600, True)
    assert serve and ttl == 30
    assert not decide(3600, True, purpose="acme")[0]
    assert not decide(90000, True)[0]
    assert audit_paths(
        [{"name": "le", "purpose": "acme", "uses_serve_stale_cache": True}]
    )
    print("dns_serve_stale_rfc8767: ok")


if __name__ == "__main__":
    _self_check()
    sys.exit(0)
