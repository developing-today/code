#!/usr/bin/env python3
"""Remote-access proof v2 per-request binding core (#21543).

The landed v1 policy (PR #28215) deliberately does not bind HTTP
method/path/query/body/Host. This is the remaining v2 leg as a pure
core: a proof carries a domain-separated digest of the exact
request it authorizes, so a captured proof cannot be replayed
against a different route, method, host, or body. Scope separation
(Runs vs Sessions) is checked before any binding comparison, and
v1 proofs are refused on v2-required routes (never downgraded).
"""

from __future__ import annotations

import hashlib
import hmac
from urllib.parse import parse_qsl

DOMAIN = "id/remote-access/v2"
HEADER = "x-id-remote-proof"
METHODS = ("GET", "POST", "PUT", "PATCH", "DELETE")
SCOPES = {"runs": "/v1/runs", "sessions": "/v1/sessions"}
MAX_TTL_SECS = 3600


class BindingError(ValueError):
    pass


def _canonical_query(query):
    if not query:
        return ""
    pairs = parse_qsl(query, keep_blank_values=True)
    return "&".join(f"{k}={v}" for k, v in sorted(pairs))


def canonical_request(method, path, query, host, body):
    """Canonical form a v2 proof binds. Ambiguous requests refuse."""
    if not isinstance(method, str) or method.upper() not in METHODS:
        raise BindingError(f"method {method!r} not bindable")
    if not isinstance(path, str) or not path.startswith("/"):
        raise BindingError("path must be absolute")
    if "#" in path or " " in path or "\\" in path:
        raise BindingError("path carries fragment/space/backslash")
    if not isinstance(host, str) or not host.strip():
        raise BindingError("host required for v2 binding")
    host = host.strip().lower()
    if "/" in host or "@" in host or " " in host:
        raise BindingError("host must be an authority, not a URL")
    if isinstance(body, str):
        body = body.encode()
    if body is None:
        body = b""
    if not isinstance(body, (bytes, bytearray)):
        raise BindingError("body must be bytes")
    return {
        "method": method.upper(),
        "path": path,
        "query": _canonical_query(query or ""),
        "host": host,
        "body_sha256": hashlib.sha256(bytes(body)).hexdigest(),
    }


def binding_digest(canon):
    lines = [
        DOMAIN,
        canon["method"],
        canon["path"],
        canon["query"],
        canon["host"],
        canon["body_sha256"],
    ]
    return hashlib.sha256("\n".join(lines).encode()).hexdigest()


def scope_for_path(path):
    for scope, prefix in SCOPES.items():
        if path == prefix or path.startswith(prefix + "/"):
            return scope
    return None


def verify(proof, method, path, query, host, body, now):
    """Verify a v2 proof dict against the live request.

    proof: {version, scope, issued_at, expires_at, digest}.
    Returns the bound scope; raises BindingError naming the refusal.
    """
    if not isinstance(proof, dict):
        raise BindingError("proof must be an object")
    if proof.get("version") != 2:
        raise BindingError("v1 proof refused on v2-required route; no downgrade")
    scope = scope_for_path(path)
    if scope is None:
        raise BindingError(f"path {path!r} is not a remote-access route")
    if proof.get("scope") != scope:
        raise BindingError(
            f"scope mismatch: proof is {proof.get('scope')!r}, route needs {scope!r}"
        )
    issued, expires = proof.get("issued_at"), proof.get("expires_at")
    if not isinstance(issued, (int, float)) or not isinstance(expires, (int, float)):
        raise BindingError("proof window must be numeric")
    if expires <= issued:
        raise BindingError("inverted proof window")
    if expires - issued > MAX_TTL_SECS:
        raise BindingError("proof TTL exceeds 3600s clamp")
    if now < issued or now >= expires:
        raise BindingError("proof outside its validity window")
    canon = canonical_request(method, path, query, host, body)
    expected = binding_digest(canon)
    presented = proof.get("digest") or ""
    if not hmac.compare_digest(str(presented), expected):
        raise BindingError(
            "request binding mismatch: proof was issued "
            "for a different method/path/query/host/body"
        )
    return {"scope": scope, "digest": expected, "canonical": canon}


def extract_proof_header(headers):
    """Exactly one proof header; duplicates are malformed, not merged."""
    values = [v for k, v in headers if k.lower() == HEADER]
    if not values:
        raise BindingError("missing X-Id-Remote-Proof header")
    if len(values) > 1:
        raise BindingError("duplicate X-Id-Remote-Proof headers refused")
    return values[0]


def replay_key(proof_id, digest):
    """Replay cache key: same proof id with a different digest is a
    replay attempt, not a second legitimate request."""
    if not proof_id or not digest:
        raise BindingError("proof_id and digest required")
    return f"{proof_id}:{digest}"


def _self_check():
    canon = canonical_request("post", "/v1/runs", "b=2&a=1", "Example.COM", b"{}")
    proof = {
        "version": 2,
        "scope": "runs",
        "issued_at": 100,
        "expires_at": 200,
        "digest": binding_digest(canon),
    }
    assert (
        verify(proof, "POST", "/v1/runs", "a=1&b=2", "example.com", b"{}", 150)["scope"]
        == "runs"
    )
    print("remote_proof_v2_binding self-check ok")


if __name__ == "__main__":
    _self_check()
