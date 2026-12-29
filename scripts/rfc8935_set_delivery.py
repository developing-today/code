#!/usr/bin/env python3
"""RFC 8935 SET push-delivery receiver checks (#27285).

A Security Event Token (SET) push receiver must require
``Content-Type: application/secevent+jwt``, answer a valid SET with an empty
HTTP 202, and deduplicate retries on the (iss, jti) pair so redelivery is
idempotent. TLS peer validation uses DNS-ID / DANE rather than accepting any
certificate the transmitter presents.
"""

from __future__ import annotations

import sys

SET_CONTENT_TYPE = "application/secevent+jwt"


def content_type_ok(header: str | None) -> bool:
    if not header:
        return False
    media_type = header.split(";", 1)[0].strip().lower()
    return media_type == SET_CONTENT_TYPE


def validate_tls_peer(
    expected_host: str,
    dns_ids: list[str],
    dane_tlsa: list[str] | None = None,
    dane_required: bool = False,
) -> list[str]:
    """Return TLS validation findings; empty means the peer is acceptable."""
    findings: list[str] = []
    host = expected_host.rstrip(".").lower()
    ids = [d.rstrip(".").lower() for d in dns_ids]
    if host not in ids:
        findings.append(f"DNS-ID {host!r} not present in certificate {ids!r}")
    if dane_required and not dane_tlsa:
        findings.append("DANE TLSA records required but none supplied")
    return findings


class SetReceiver:
    """Minimal RFC 8935 push receiver with (iss, jti) deduplication."""

    def __init__(self) -> None:
        self._seen: set[tuple[str, str]] = set()
        self.accepted: list[tuple[str, str]] = []

    def receive(
        self, content_type: str | None, claims: dict
    ) -> tuple[int, bytes, bool]:
        """Return (status, body, was_duplicate) for one pushed SET."""
        if not content_type_ok(content_type):
            return 400, b"unsupported content type", False
        iss = claims.get("iss")
        jti = claims.get("jti")
        if not isinstance(iss, str) or not iss:
            return 400, b"missing iss", False
        if not isinstance(jti, str) or not jti:
            return 400, b"missing jti", False
        key = (iss, jti)
        if key in self._seen:
            # Idempotent retry: same empty 202, no second acceptance.
            return 202, b"", True
        self._seen.add(key)
        self.accepted.append(key)
        return 202, b"", False


def check_receiver_config(config: dict) -> list[str]:
    findings: list[str] = []
    if config.get("content_type") != SET_CONTENT_TYPE:
        findings.append(f"endpoint must require {SET_CONTENT_TYPE}")
    if config.get("success_status") != 202:
        findings.append("valid SET must return HTTP 202")
    if config.get("success_body"):
        findings.append("202 response body must be empty")
    if not config.get("dedupe_iss_jti"):
        findings.append("receiver must deduplicate on (iss, jti)")
    if not config.get("tls_dns_id_validation"):
        findings.append("TLS DNS-ID validation must be enabled")
    return findings


def main(argv: list[str]) -> int:
    receiver = SetReceiver()
    status, body, _ = receiver.receive(
        SET_CONTENT_TYPE, {"iss": "https://idp.example", "jti": "1"}
    )
    print(f"first delivery: status={status} body={body!r}")
    status, body, dup = receiver.receive(
        SET_CONTENT_TYPE, {"iss": "https://idp.example", "jti": "1"}
    )
    print(f"retry: status={status} duplicate={dup} accepted={len(receiver.accepted)}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
