"""RFC 4493 AES-CMAC conformance helper (issue #27482).

Pure-stdlib AES-128 block encryption plus the CMAC construction:
GF(2^128) subkey derivation (K1/K2, branchless mask selection so the
reduction does not branch on key material), 10* padding of a final
partial/empty block, and MSB-first truncation (a truncated tag is
always a prefix of the full tag).

Grounded in doc/20261217220201_research_supplement-rfc4493-aes-cmac-subkeys-padding-truncation/README.md
(batch 21513-b318 Track B, cells B421-B423). Refs #21513, #18437, #20785.
Library module; no command line (operator-script contract #3352).
"""

from __future__ import annotations

import hmac

_BLOCK = 16
_RB = 0x87  # GF(2^128) reduction polynomial low byte (x^7+x^2+x+1)


def _gf_mul(a: int, b: int) -> int:
    """Multiply in GF(2^8) modulo the AES polynomial x^8+x^4+x^3+x+1."""
    result = 0
    for _ in range(8):
        result ^= a if b & 1 else 0
        a = ((a << 1) ^ (0x1B if a & 0x80 else 0)) & 0xFF
        b >>= 1
    return result


def _build_sbox() -> list[int]:
    sbox = []
    for value in range(256):
        inverse = 0
        if value:
            # Multiplicative inverse via Fermat: value**254 in GF(2^8).
            inverse, base, exponent = 1, value, 254
            while exponent:
                if exponent & 1:
                    inverse = _gf_mul(inverse, base)
                base = _gf_mul(base, base)
                exponent >>= 1
        affine = inverse
        for shift in (1, 2, 3, 4):
            affine ^= ((inverse << shift) | (inverse >> (8 - shift))) & 0xFF
        sbox.append((affine ^ 0x63) & 0xFF)
    return sbox


_SBOX = _build_sbox()
_RCON = [0x01, 0x02, 0x04, 0x08, 0x10, 0x20, 0x40, 0x80, 0x1B, 0x36]


def aes128_encrypt_block(key: bytes, block: bytes) -> bytes:
    """Encrypt one 16-byte block under a 16-byte AES-128 key."""
    if len(key) != _BLOCK or len(block) != _BLOCK:
        raise ValueError("AES-128 key and block must each be 16 bytes")
    words = [list(key[i : i + 4]) for i in range(0, 16, 4)]
    for round_index in range(1, 11):
        previous = words[-1]
        rotated = previous[1:] + previous[:1]
        substituted = [_SBOX[byte] for byte in rotated]
        substituted[0] ^= _RCON[round_index - 1]
        for offset in range(4):
            source = substituted if offset == 0 else words[-1]
            words.append([a ^ b for a, b in zip(words[-4], source)])
    round_keys = [
        bytes(byte for word in words[r * 4 : (r + 1) * 4] for byte in word)
        for r in range(11)
    ]

    state = [b ^ k for b, k in zip(block, round_keys[0])]
    for round_index in range(1, 11):
        state = [_SBOX[byte] for byte in state]
        # ShiftRows: state index is column-major (row = index % 4).
        state = [
            state[(index % 4) + 4 * ((index // 4 + index % 4) % 4)]
            for index in range(16)
        ]
        if round_index < 10:
            mixed = [0] * 16
            for column in range(4):
                a = state[column * 4 : (column + 1) * 4]
                mixed[column * 4 + 0] = (
                    _gf_mul(a[0], 2) ^ _gf_mul(a[1], 3) ^ a[2] ^ a[3]
                )
                mixed[column * 4 + 1] = (
                    a[0] ^ _gf_mul(a[1], 2) ^ _gf_mul(a[2], 3) ^ a[3]
                )
                mixed[column * 4 + 2] = (
                    a[0] ^ a[1] ^ _gf_mul(a[2], 2) ^ _gf_mul(a[3], 3)
                )
                mixed[column * 4 + 3] = (
                    _gf_mul(a[0], 3) ^ a[1] ^ a[2] ^ _gf_mul(a[3], 2)
                )
            state = mixed
        state = [b ^ k for b, k in zip(state, round_keys[round_index])]
    return bytes(state)


def _double(block: bytes) -> bytes:
    """Multiply by x in GF(2^128); branchless on the outgoing MSB."""
    value = int.from_bytes(block, "big")
    # mask is 0x87 when the MSB was set, else 0, with no data branch.
    mask = _RB & (-(value >> 127))
    return (((value << 1) & ((1 << 128) - 1)) ^ mask).to_bytes(_BLOCK, "big")


def subkeys(key: bytes) -> tuple[bytes, bytes, bytes]:
    """Return (L, K1, K2) per RFC 4493 section 2.3."""
    if len(key) != _BLOCK:
        raise ValueError("AES-128 key must be 16 bytes")
    ell = aes128_encrypt_block(key, bytes(_BLOCK))
    k1 = _double(ell)
    k2 = _double(k1)
    return ell, k1, k2


def cmac(key: bytes, message: bytes) -> bytes:
    """Full 16-byte AES-CMAC tag (RFC 4493 section 2.4)."""
    _, k1, k2 = subkeys(key)
    block_count = max(1, (len(message) + _BLOCK - 1) // _BLOCK)
    last = message[(block_count - 1) * _BLOCK :]
    if len(last) == _BLOCK:
        last = bytes(a ^ b for a, b in zip(last, k1))
    else:
        padded = last + b"\x80" + bytes(_BLOCK - len(last) - 1)
        last = bytes(a ^ b for a, b in zip(padded, k2))
    state = bytes(_BLOCK)
    for index in range(block_count - 1):
        block = message[index * _BLOCK : (index + 1) * _BLOCK]
        state = aes128_encrypt_block(key, bytes(a ^ b for a, b in zip(state, block)))
    return aes128_encrypt_block(key, bytes(a ^ b for a, b in zip(state, last)))


def truncate(tag: bytes, length: int) -> bytes:
    """MSB-first truncation: keep the first ``length`` bytes of the tag."""
    if not 1 <= length <= len(tag):
        raise ValueError(f"truncation length {length} outside [1, {len(tag)}]")
    return tag[:length]


def verify_truncated(key: bytes, message: bytes, truncated: bytes) -> bool:
    """Constant-time check of an MSB-first truncated tag."""
    if not 1 <= len(truncated) <= _BLOCK:
        return False
    return hmac.compare_digest(truncate(cmac(key, message), len(truncated)), truncated)
