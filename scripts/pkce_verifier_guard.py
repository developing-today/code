#!/usr/bin/env python3
"""PKCE verifier guard: 256-bit S256-only, no telemetry leakage (#25837).

Complements ``oauth_pkce_policy.py`` (template config) with the
runtime half for public clients (CLI, desktop, SPA):

* ``code_verifier`` is exactly 32 CSPRNG octets, base64url without
  padding -- 43 characters, 256 bits of entropy (RFC 7636 allows
  43-128 chars; this policy pins the 256-bit form so entropy is
  never negotiated down by a shorter verifier).
* Only ``S256`` challenges are produced or accepted; ``plain`` (and
  a missing method, which RFC 7636 defaults to ``plain``) is a
  downgrade and is refused.
* The verifier never appears in telemetry or access logs: field
  names carrying it, and log/telemetry values containing the actual
  verifier string, are findings.
"""

from __future__ import annotations

import base64
import hashlib
import re
import secrets
import sys

VERIFIER_OCTETS = 32
VERIFIER_LENGTH = 43  # base64url(32 octets) without padding
_VERIFIER_RE = re.compile(r"^[A-Za-z0-9\-._~]{43}$")
_CHALLENGE_RE = re.compile(r"^[A-Za-z0-9\-_]{43}$")
_SENSITIVE_FIELD = re.compile(r"code[_-]?verifier|pkce[_-]?verifier", re.IGNORECASE)


def _b64url(raw: bytes) -> str:
    return base64.urlsafe_b64encode(raw).rstrip(b"=").decode("ascii")


def generate_verifier(randbytes=secrets.token_bytes) -> str:
    """Mint a verifier from exactly 32 CSPRNG octets."""
    raw = randbytes(VERIFIER_OCTETS)
    if len(raw) != VERIFIER_OCTETS:
        raise ValueError(f"CSPRNG returned {len(raw)} octets, need {VERIFIER_OCTETS}")
    return _b64url(raw)


def validate_verifier(verifier: str) -> list[str]:
    findings: list[str] = []
    if len(verifier) != VERIFIER_LENGTH:
        findings.append(
            f"code_verifier length {len(verifier)} != {VERIFIER_LENGTH} "
            "(256-bit base64url form required)"
        )
    if "=" in verifier:
        findings.append(
            "code_verifier carries base64 padding; unpadded base64url required"
        )
    if not _VERIFIER_RE.match(verifier):
        findings.append(
            "code_verifier outside the RFC 7636 unreserved charset / length"
        )
    return findings


def challenge_for(verifier: str) -> str:
    """S256 challenge: base64url(SHA-256(ASCII(verifier))), unpadded."""
    problems = validate_verifier(verifier)
    if problems:
        raise ValueError("; ".join(problems))
    return _b64url(hashlib.sha256(verifier.encode("ascii")).digest())


def validate_authorize_params(params: dict, public_client: bool = True) -> list[str]:
    """Judge an authorization request's PKCE parameters."""
    findings: list[str] = []
    method = params.get("code_challenge_method")
    challenge = params.get("code_challenge")
    if not challenge:
        if public_client:
            findings.append(
                "public client authorization request without code_challenge"
            )
        return findings
    if method is None:
        findings.append(
            "missing code_challenge_method defaults to plain; S256 must be explicit"
        )
    elif method != "S256":
        findings.append(
            f"code_challenge_method {method!r} refused; S256 only, no plain downgrade"
        )
    if challenge is not None and not _CHALLENGE_RE.match(str(challenge)):
        findings.append(
            "code_challenge is not a 43-char unpadded base64url SHA-256 digest"
        )
    if "code_verifier" in params:
        findings.append(
            "code_verifier present in authorization request; it belongs only at the token endpoint"
        )
    return findings


def audit_telemetry(records: list[dict], verifier: str | None = None) -> list[str]:
    """Flag verifier leakage into telemetry/access-log records."""
    findings: list[str] = []
    for index, record in enumerate(records):
        for key, value in record.items():
            if _SENSITIVE_FIELD.search(str(key)):
                findings.append(f"record {index} carries sensitive field {key!r}")
            if verifier and isinstance(value, str) and verifier in value:
                findings.append(
                    f"record {index} field {key!r} contains the code_verifier value"
                )
    return findings


def _self_check() -> int:
    verifier = generate_verifier(lambda n: bytes(range(n)))
    assert len(verifier) == VERIFIER_LENGTH and validate_verifier(verifier) == []
    challenge = challenge_for(verifier)
    assert (
        validate_authorize_params(
            {"code_challenge": challenge, "code_challenge_method": "S256"}
        )
        == []
    )
    assert validate_authorize_params(
        {"code_challenge": verifier, "code_challenge_method": "plain"}
    )
    assert audit_telemetry([{"event": "login", "code_verifier": verifier}], verifier)
    assert audit_telemetry([{"event": "login", "method": "S256"}], verifier) == []
    print("pkce_verifier_guard self-check ok")
    return 0


if __name__ == "__main__":
    sys.exit(_self_check())
