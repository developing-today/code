#!/usr/bin/env python3
"""CanonicalEnvelopeV1 (ID-ENV/1) pure core (#21548, IDEA-0594).

Wire-invariant signed envelope: canonical TLV encoding (strictly
increasing unique tags, bounded lengths), reply_route_hash bound
inside the signed bytes, an ordered capability-attenuation chain
that may only narrow, replay-nonce tracking, and receipt-time
revocation. Signature verification is injected by the host
(Ed25519); carrier labels (QUIC/WSS/REST/...) never enter the
signed bytes, so one envelope verifies identically on any carrier.
"""

from __future__ import annotations

import hashlib
import hmac
from dataclasses import dataclass

TAG_REPLY_ROUTE = 0x0010
TAG_CAPS = 0x0020
TAG_NONCE = 0x0030
TAG_JOURNAL_LINK = 0x0040
MAX_FIELD = 1 << 16
CARRIERS = ("quic", "wss", "rest", "email", "mqtt", "tor", "idbundle")


def encode_tlv(fields: dict[int, bytes]) -> bytes:
    """Canonical TLV: tags strictly increasing, each field bounded.
    Dict insertion order never affects the encoding."""
    out = bytearray()
    for tag in sorted(fields):
        value = fields[tag]
        if not 0 <= tag <= 0xFFFF:
            raise ValueError(f"tag out of range: {tag}")
        if len(value) > MAX_FIELD:
            raise ValueError(f"field {tag:#x} exceeds {MAX_FIELD} bytes")
        out += tag.to_bytes(2, "big") + len(value).to_bytes(4, "big") + value
    return bytes(out)


def decode_tlv(data: bytes) -> dict[int, bytes]:
    """Strict decode: rejects duplicate/out-of-order tags, truncated
    headers or values, and oversized fields. Non-canonical input is
    refused, never repaired."""
    fields: dict[int, bytes] = {}
    pos, last_tag = 0, -1
    while pos < len(data):
        if pos + 6 > len(data):
            raise ValueError("truncated TLV header")
        tag = int.from_bytes(data[pos : pos + 2], "big")
        length = int.from_bytes(data[pos + 2 : pos + 6], "big")
        pos += 6
        if tag <= last_tag:
            raise ValueError("TLV tags not strictly increasing")
        if length > MAX_FIELD:
            raise ValueError(f"field {tag:#x} exceeds {MAX_FIELD} bytes")
        if pos + length > len(data):
            raise ValueError("truncated TLV value")
        fields[tag] = data[pos : pos + length]
        last_tag, pos = tag, pos + length
    return fields


def reply_route_hash(route: bytes) -> bytes:
    return hashlib.blake2b(route, digest_size=32, person=b"id-env-r").digest()


@dataclass(frozen=True)
class Envelope:
    reply_route: bytes
    cap_chain: tuple[frozenset[str], ...]  # ordered attenuation links
    nonce: bytes
    journal_link: bytes = b""

    def signed_bytes(self) -> bytes:
        """Bytes covered by the signature. The reply route enters only
        as its hash, so a carrier cannot rewrite the route without
        invalidating the signature."""
        caps = b"\x1e".join(
            b"\x1f".join(sorted(c.encode() for c in link)) for link in self.cap_chain
        )
        return encode_tlv(
            {
                TAG_REPLY_ROUTE: reply_route_hash(self.reply_route),
                TAG_CAPS: caps,
                TAG_NONCE: self.nonce,
                TAG_JOURNAL_LINK: self.journal_link,
            }
        )


def check_attenuation(chain: tuple[frozenset[str], ...]) -> None:
    """Each link may only narrow (subset of) its parent; widening at
    any step refuses the whole chain."""
    if not chain:
        raise ValueError("capability chain must not be empty")
    for parent, child in zip(chain, chain[1:]):
        if not child <= parent:
            raise ValueError(f"attenuation widened: {sorted(child - parent)}")


class ReplayWindow:
    """Seen-nonce set with a hard cap; a full window refuses new
    nonces rather than forgetting old ones (forgetting would reopen
    replay)."""

    def __init__(self, cap: int = 4096) -> None:
        self.cap = cap
        self._seen: set[bytes] = set()

    def admit(self, nonce: bytes) -> bool:
        if nonce in self._seen:
            return False
        if len(self._seen) >= self.cap:
            return False
        self._seen.add(nonce)
        return True


def verify_envelope(
    env: Envelope,
    signature: bytes,
    verify,
    *,
    carrier: str,
    revoked_signers: frozenset[bytes],
    signer: bytes,
    replay: ReplayWindow,
) -> bool:
    """Full receipt check. Order matters: carrier is validated but
    never signed; revocation is judged at receipt time; the nonce is
    consumed only after the signature verifies, so a forged envelope
    cannot burn a victim's nonce."""
    if carrier not in CARRIERS:
        raise ValueError(f"unknown carrier {carrier!r}")
    check_attenuation(env.cap_chain)
    if signer in revoked_signers:
        return False
    if not verify(env.signed_bytes(), signature):
        return False
    return replay.admit(env.nonce)


def route_matches(env: Envelope, presented_hash: bytes) -> bool:
    return hmac.compare_digest(reply_route_hash(env.reply_route), presented_hash)


def _self_check() -> None:
    env = Envelope(b"route", (frozenset({"read", "write"}), frozenset({"read"})), b"n1")
    assert decode_tlv(env.signed_bytes())[TAG_NONCE] == b"n1"
    check_attenuation(env.cap_chain)
    print("canonical_envelope self-check ok")


if __name__ == "__main__":
    _self_check()
