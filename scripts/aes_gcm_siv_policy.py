#!/usr/bin/env python3
"""AES-GCM-SIV (RFC 8452) adoption policy for AEAD paths (#24060).

Plain AES-GCM with random 96-bit nonces is safe only below the birthday
bound per key; stateless or multi-writer paths cannot guarantee nonce
uniqueness, so they must use AEAD_AES_256_GCM_SIV (nonce-misuse resistant),
chunk large payloads with per-chunk derived nonces, and rotate keys on a
message-count budget.
"""

import math
import sys

NONCE_BITS = 96
DEFAULT_CHUNK = 1024 * 1024


def nonce_collision_probability(messages, nonce_bits=NONCE_BITS):
    if messages < 2:
        return 0.0
    # Birthday approximation: 1 - exp(-n^2 / 2^(bits+1))
    return -math.expm1(-(messages * messages) / (2.0 ** (nonce_bits + 1)))


def max_messages(max_probability, nonce_bits=NONCE_BITS):
    if not 0 < max_probability < 1:
        raise ValueError("max_probability must be in (0, 1)")
    return int(math.sqrt(-math.log1p(-max_probability) * 2.0 ** (nonce_bits + 1)))


def recommend(algorithm, nonce_source, stateless, multi_writer, messages_per_key):
    """Return (decision, reasons). decision: keep | migrate | rotate."""
    reasons = []
    misuse_prone = stateless or multi_writer or nonce_source == "random"
    if algorithm == "AES-256-GCM-SIV":
        return "keep", ["already nonce-misuse resistant"]
    if algorithm != "AES-256-GCM":
        return "migrate", [f"unknown/plain algorithm {algorithm!r}"]
    if stateless or multi_writer:
        reasons.append("stateless/multi-writer path cannot guarantee nonce uniqueness")
    if nonce_source == "random":
        p = nonce_collision_probability(messages_per_key)
        reasons.append(
            f"random 96-bit nonce collision probability {p:.3g} at {messages_per_key} msgs/key"
        )
        if p > 2**-32:
            reasons.append("exceeds 2^-32 collision budget")
    if misuse_prone and reasons:
        return "migrate", reasons + ["use AEAD_AES_256_GCM_SIV"]
    if messages_per_key > max_messages(2**-32):
        return "rotate", ["message budget for counter nonces exhausted"]
    return "keep", ["counter nonces, single writer, within budget"]


def chunk_plan(payload_bytes, chunk_bytes=DEFAULT_CHUNK):
    if payload_bytes < 0 or chunk_bytes <= 0:
        raise ValueError("sizes must be positive")
    chunks = max(1, math.ceil(payload_bytes / chunk_bytes))
    return {
        "chunks": chunks,
        "chunk_bytes": chunk_bytes,
        "nonce_derivation": "base_nonce XOR chunk_index (never reuse across chunks)",
        "final_chunk_authenticated": True,
    }


def main():
    assert nonce_collision_probability(1) == 0.0
    assert max_messages(2**-32) > 2**31
    assert recommend("AES-256-GCM", "random", True, False, 10**6)[0] == "migrate"
    assert recommend("AES-256-GCM", "counter", False, False, 1000)[0] == "keep"
    assert chunk_plan(3 * DEFAULT_CHUNK + 1)["chunks"] == 4
    print("aes_gcm_siv_policy: ok")
    return 0


if __name__ == "__main__":
    sys.exit(main())
