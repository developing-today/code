#!/usr/bin/env python3
"""OAuth token-introspection guard (#25847, RFC 7662).

A resource server must require ``active === true`` -- the JSON
boolean, not a truthy string/number -- before reading any other
introspection metadata, must cache a positive response strictly
below ``min(cap, exp - now)``, and must answer invalid/revoked
tokens with the uniform ``{"active": false}`` and nothing else, so
the endpoint is not an oracle for token state.
"""

import re
import sys

METADATA_FIELDS = (
    "scope",
    "client_id",
    "username",
    "sub",
    "aud",
    "iss",
    "exp",
    "iat",
    "nbf",
    "jti",
    "token_type",
)
TRUTHY_ACTIVE_RE = re.compile(
    r"""(?:if|while|and|or|not|\?)\s*\(?\s*[\w.\[\]"']*active[\w.\[\]"']*"""
    r"""\s*(?:\)|:|\?|&&|\|\|)"""
)
STRING_ACTIVE_RE = re.compile(r"""active["']?\s*(?:==|===)\s*["']true["']""")
METADATA_READ_RE = re.compile(
    r"""(?:resp|response|introspection|data|body)"""
    r"""(?:\.|\[["'])(?:scope|sub|client_id|username|aud)"""
)
STRICT_ACTIVE_RE = re.compile(r"""active["'\]]*\s*(?:is|===|==)\s*(?:True|true)\b""")
UNBOUNDED_CACHE_RE = re.compile(
    r"""(?:cache|Cache)\s*(?:\[|\.set\(|\.put\()[^\n]*"""
    r"""(?:resp|response|introspection)"""
)


def check_introspection(resp, now, cache_ttl_seconds=None, cache_cap_seconds=300):
    """Findings for one introspection response + caching decision."""
    findings = []
    if not isinstance(resp, dict) or "active" not in resp:
        return ["introspection: response without an 'active' member"]
    active = resp["active"]
    if active is not True:
        if active is not False:
            findings.append(
                f"introspection: active={active!r} is not the JSON "
                "boolean; require active === true, never truthiness"
            )
        leaked = [f for f in METADATA_FIELDS if f in resp]
        if leaked:
            findings.append(
                "introspection: inactive response carries metadata "
                f'{leaked}; answer the uniform {{"active": false}}'
            )
        if cache_ttl_seconds:
            findings.append(
                "introspection: inactive response cached; a revoked "
                "token must not be pinned by a negative cache entry"
            )
        return findings
    exp = resp.get("exp")
    if not isinstance(exp, (int, float)) or isinstance(exp, bool):
        findings.append(
            "introspection: active response without numeric exp; "
            "cache lifetime cannot be bounded"
        )
        remaining = None
    else:
        remaining = exp - now
        if remaining <= 0:
            findings.append(
                "introspection: active response already expired "
                f"(exp-now={remaining}); treat as inactive"
            )
    if cache_ttl_seconds is not None:
        if cache_ttl_seconds <= 0:
            findings.append("introspection: non-positive cache TTL")
        elif remaining is not None and remaining > 0:
            bound = min(cache_cap_seconds, remaining)
            if cache_ttl_seconds >= bound:
                findings.append(
                    f"introspection: cache TTL {cache_ttl_seconds}s "
                    f"not strictly below min(cap, exp-now)={bound}s; "
                    "a revoked token would outlive its grant"
                )
    return findings


def audit_source(text):
    """Findings for one introspection-client source text."""
    findings = []
    if not isinstance(text, str) or not text.strip():
        return ["source: empty client, introspection checks unverified"]
    if STRING_ACTIVE_RE.search(text):
        findings.append(
            'source: active compared to the string "true"; RFC 7662 '
            "active is a JSON boolean, require active === true"
        )
    strict = bool(STRICT_ACTIVE_RE.search(text))
    if METADATA_READ_RE.search(text) and not strict:
        findings.append(
            "source: introspection metadata read without a strict "
            "active === true check first"
        )
    elif TRUTHY_ACTIVE_RE.search(text) and not strict:
        findings.append(
            'source: truthiness check on active; "false"/1 would '
            "pass -- require active === true"
        )
    for match in UNBOUNDED_CACHE_RE.finditer(text):
        line = text[match.start() : text.find("\n", match.start())]
        if "ttl" not in line.lower() and "exp" not in line.lower():
            findings.append(
                "source: introspection response cached without a "
                "TTL bound below min(cap, exp - now)"
            )
    return findings


def _self_check():
    assert (
        check_introspection(
            {"active": True, "exp": 2000, "scope": "read"},
            now=1000,
            cache_ttl_seconds=60,
        )
        == []
    )
    assert check_introspection({"active": False}, now=1000) == []
    assert len(check_introspection({"active": "true"}, now=1000)) == 1
    assert audit_source('if resp["active"] is True: use(resp.scope)') == []
    print("oauth_introspection_guard self-check OK")
    return 0


if __name__ == "__main__":
    sys.exit(_self_check())
