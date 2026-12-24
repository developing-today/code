#!/usr/bin/env python3
"""Verified filtered sync streams + adaptive rendezvous PoW (#22845).

Bounded policy core: a filtered stream is either verified
(Merkle/signature-checked carrier) or explicitly proxy-trusted --
never silently both -- and public rendezvous relays raise
proof-of-work difficulty adaptively under load, with key-fetch
amplification bounded per requester.
"""

from __future__ import annotations

import sys

VERIFIED_CARRIERS = ("car-merkle", "signed-envelope")
PROXY_TRUSTED_CARRIERS = ("jetstream-json", "proxy-json-relay")
MAX_KEY_FETCHES_PER_REQUEST = 4


def stream_findings(stream: dict) -> list[str]:
    findings: list[str] = []
    carrier = stream.get("carrier")
    claim = stream.get("trust_claim")
    if carrier in VERIFIED_CARRIERS:
        if not stream.get("verification"):
            findings.append(
                f"verified carrier {carrier} without verification method named"
            )
        if claim not in (None, "verified"):
            findings.append(f"carrier {carrier} mislabelled as {claim!r}")
    elif carrier in PROXY_TRUSTED_CARRIERS:
        if claim == "verified":
            findings.append(
                f"proxy-trusted carrier {carrier} claimed verified; "
                "filtered JSON relays are not Merkle-verified"
            )
        if claim != "proxy-trusted":
            findings.append(
                f"proxy-trusted carrier {carrier} must be labelled proxy-trusted"
            )
    else:
        findings.append(f"unknown carrier {carrier!r} refused")
    if stream.get("filter") and not stream.get("filter_bound_to_carrier"):
        findings.append("filter not bound to carrier; proxy could widen it silently")
    return findings


def pow_difficulty(load_ratio: float, base_bits: int = 16, max_bits: int = 28) -> int:
    """Tor Prop#327-style: difficulty rises only under load."""
    if load_ratio < 0:
        raise ValueError("load_ratio must be non-negative")
    if load_ratio <= 0.5:
        return 0
    if load_ratio <= 0.75:
        return base_bits
    if load_ratio <= 0.9:
        return min(base_bits + 4, max_bits)
    return max_bits


def pow_findings(relay: dict) -> list[str]:
    findings: list[str] = []
    if relay.get("public") and not relay.get("adaptive_pow"):
        findings.append("public rendezvous relay without adaptive PoW backpressure")
    difficulty = relay.get("difficulty_bits", 0)
    expected = pow_difficulty(relay.get("load_ratio", 0.0))
    if difficulty < expected:
        findings.append(
            f"difficulty {difficulty} bits below adaptive floor {expected} "
            f"at load {relay.get('load_ratio')}"
        )
    fetches = relay.get("key_fetches_per_request", 0)
    if fetches > MAX_KEY_FETCHES_PER_REQUEST:
        findings.append(
            f"key-fetch amplification: {fetches} fetches/request "
            f"> bound {MAX_KEY_FETCHES_PER_REQUEST}"
        )
    if relay.get("pow_required_for_known_peers"):
        findings.append(
            "PoW demanded of established peers; backpressure "
            "applies to new/anonymous rendezvous only"
        )
    return findings


def _self_check() -> int:
    assert (
        stream_findings(
            {
                "carrier": "car-merkle",
                "verification": "merkle-root",
                "trust_claim": "verified",
            }
        )
        == []
    )
    assert stream_findings({"carrier": "jetstream-json", "trust_claim": "verified"})
    assert pow_difficulty(0.4) == 0 and pow_difficulty(0.95) == 28
    print("filtered_sync_pow_guard self-check OK")
    return 0


if __name__ == "__main__":
    sys.exit(_self_check())
