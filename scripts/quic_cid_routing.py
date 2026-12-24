#!/usr/bin/env python3
"""QUIC L4 load-balancer CID routing & 0-RTT replay policy (#26506).

Deployment-spec model for RFC 9000 QUIC behind an L4 load balancer:

* Destination Connection IDs issued by a backend encode that backend's
  routing id (version byte, 2-byte server id, 4-byte sequence, 1-byte XOR
  checksum), so the balancer routes any packet -- including after client
  address migration -- by DCID alone, with no per-connection state.
  Unknown ids or bad checksums are unroutable, never guessed.
* Stateless-reset tokens are HMAC-style derivations (SHA-256 over a shared
  cluster key and the CID, truncated to 16 bytes per RFC 9000 s10.3), so
  any backend holding the key can verify/issue a reset for a connection it
  no longer has state for, and a forged token does not verify.
* 0-RTT early data is replayable by construction, so it is accepted only
  for idempotent methods, within the ticket-age bound, under the early
  data byte cap, and with an anti-replay nonce not seen before.

Refs #21513; source supplement
research-supplement-rfc9000-quic-transport-21513-b239-v1.
"""

from __future__ import annotations

import hashlib
import hmac
import json

CID_VERSION = 1
CID_LENGTH = 8
RESET_TOKEN_LENGTH = 16
IDEMPOTENT_METHODS = frozenset({"GET", "HEAD", "OPTIONS", "PUT", "DELETE"})


def _checksum(body: bytes) -> int:
    value = 0
    for byte in body:
        value ^= byte
    return value


def mint_cid(server_id: int, sequence: int) -> bytes:
    if not 0 <= server_id <= 0xFFFF:
        raise ValueError("server_id must fit in 2 bytes")
    if not 0 <= sequence <= 0xFFFFFFFF:
        raise ValueError("sequence must fit in 4 bytes")
    body = (
        bytes([CID_VERSION])
        + server_id.to_bytes(2, "big")
        + sequence.to_bytes(4, "big")
    )
    return body + bytes([_checksum(body)])


def parse_cid(cid: bytes) -> int | None:
    """Return the encoded server id, or None if unroutable."""
    if len(cid) != CID_LENGTH or cid[0] != CID_VERSION:
        return None
    if _checksum(cid[:-1]) != cid[-1]:
        return None
    return int.from_bytes(cid[1:3], "big")


class RoutingTable:
    """Stateless DCID -> backend routing for the L4 balancer."""

    def __init__(self, backends: dict[int, str]) -> None:
        self.backends = dict(backends)

    def route(self, dcid: bytes) -> str | None:
        server_id = parse_cid(dcid)
        if server_id is None:
            return None
        return self.backends.get(server_id)


def stateless_reset_token(cluster_key: bytes, cid: bytes) -> bytes:
    return hashlib.sha256(cluster_key + b"\x00" + cid).digest()[
        :RESET_TOKEN_LENGTH
    ]


def verify_reset_token(cluster_key: bytes, cid: bytes, token: bytes) -> bool:
    expected = stateless_reset_token(cluster_key, cid)
    return hmac.compare_digest(expected, token)


def evaluate_0rtt(
    *,
    method: str,
    ticket_age_seconds: float,
    max_ticket_age_seconds: float,
    early_data_bytes: int,
    max_early_data_bytes: int,
    nonce: str,
    seen_nonces: set[str],
) -> tuple[bool, str]:
    """Accept/reject 0-RTT early data; rejection names the policy clause."""
    if method.upper() not in IDEMPOTENT_METHODS:
        return False, "non-idempotent-method"
    if ticket_age_seconds > max_ticket_age_seconds:
        return False, "ticket-too-old"
    if early_data_bytes > max_early_data_bytes:
        return False, "early-data-over-cap"
    if nonce in seen_nonces:
        return False, "replay-nonce-seen"
    return True, "accepted"


def main() -> int:
    table = RoutingTable({7: "backend-7"})
    cid = mint_cid(7, 42)
    print(
        json.dumps(
            {
                "cid": cid.hex(),
                "routed_to": table.route(cid),
                "reset_token_bytes": len(
                    stateless_reset_token(b"cluster-key", cid)
                ),
            },
            indent=2,
        )
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
