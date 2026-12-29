"""RFC 3394 AES Key Wrap conformance helper (issue #27451).

Pure-stdlib AES (128/192/256) encrypt/decrypt plus the RFC 3394 wrap
schedule: plaintext must be a multiple of the 64-bit semiblock and at
least two semiblocks, the integrity check value is the constant
0xA6A6A6A6A6A6A6A6 compared in constant time on unwrap, and a failed
unwrap zeroizes its working buffer and returns no plaintext
(fail-closed).

Grounded in doc/20261217203304_research_supplement-rfc3394-aes-key-wrap-kek-integrity-iv/README.md
(batch 21513-b315 Track B, cells B418-B420). Refs #21513, #18437, #20785.
Library module; no command line (operator-script contract #3352).
"""

from __future__ import annotations

import hmac

_IV = b"\xa6" * 8
_SEMI = 8


def _gf_mul(a: int, b: int) -> int:
    result = 0
    for _ in range(8):
        result ^= a if b & 1 else 0
        a = ((a << 1) ^ (0x1B if a & 0x80 else 0)) & 0xFF
        b >>= 1
    return result


def _build_sboxes() -> tuple[list[int], list[int]]:
    sbox = []
    for value in range(256):
        inverse = 0
        if value:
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
    inv = [0] * 256
    for i, v in enumerate(sbox):
        inv[v] = i
    return sbox, inv


_SBOX, _INV_SBOX = _build_sboxes()
_RCON = [
    0x01,
    0x02,
    0x04,
    0x08,
    0x10,
    0x20,
    0x40,
    0x80,
    0x1B,
    0x36,
    0x6C,
    0xD8,
    0xAB,
    0x4D,
]


def _expand_key(key: bytes) -> list[list[int]]:
    nk = len(key) // 4
    nr = nk + 6
    words = [list(key[i : i + 4]) for i in range(0, len(key), 4)]
    for i in range(nk, 4 * (nr + 1)):
        temp = list(words[i - 1])
        if i % nk == 0:
            temp = [
                _SBOX[temp[1]] ^ _RCON[i // nk - 1],
                _SBOX[temp[2]],
                _SBOX[temp[3]],
                _SBOX[temp[0]],
            ]
        elif nk > 6 and i % nk == 4:
            temp = [_SBOX[b] for b in temp]
        words.append([words[i - nk][j] ^ temp[j] for j in range(4)])
    return words


def _add_round_key(state: list[list[int]], words: list[list[int]], rnd: int) -> None:
    for c in range(4):
        for r in range(4):
            state[r][c] ^= words[rnd * 4 + c][r]


def _shift_rows(state: list[list[int]], inverse: bool) -> None:
    for r in range(1, 4):
        shift = -r if inverse else r
        state[r] = state[r][shift:] + state[r][:shift]


def _mix_columns(state: list[list[int]], inverse: bool) -> None:
    coeffs = (14, 11, 13, 9) if inverse else (2, 3, 1, 1)
    for c in range(4):
        col = [state[r][c] for r in range(4)]
        for r in range(4):
            state[r][c] = (
                _gf_mul(col[r], coeffs[0])
                ^ _gf_mul(col[(r + 1) % 4], coeffs[1])
                ^ _gf_mul(col[(r + 2) % 4], coeffs[2])
                ^ _gf_mul(col[(r + 3) % 4], coeffs[3])
            )


def _aes_block(key: bytes, block: bytes, decrypt: bool) -> bytes:
    if len(key) not in (16, 24, 32):
        raise ValueError("KEK must be 16, 24, or 32 bytes")
    if len(block) != 16:
        raise ValueError("AES block must be 16 bytes")
    words = _expand_key(key)
    nr = len(key) // 4 + 6
    state = [[block[r + 4 * c] for c in range(4)] for r in range(4)]
    if not decrypt:
        _add_round_key(state, words, 0)
        for rnd in range(1, nr):
            state = [[_SBOX[b] for b in row] for row in state]
            _shift_rows(state, False)
            _mix_columns(state, False)
            _add_round_key(state, words, rnd)
        state = [[_SBOX[b] for b in row] for row in state]
        _shift_rows(state, False)
        _add_round_key(state, words, nr)
    else:
        _add_round_key(state, words, nr)
        for rnd in range(nr - 1, 0, -1):
            _shift_rows(state, True)
            state = [[_INV_SBOX[b] for b in row] for row in state]
            _add_round_key(state, words, rnd)
            _mix_columns(state, True)
        _shift_rows(state, True)
        state = [[_INV_SBOX[b] for b in row] for row in state]
        _add_round_key(state, words, 0)
    return bytes(state[r][c] for c in range(4) for r in range(4))


def wrap(kek: bytes, plaintext: bytes) -> bytes:
    """Wrap key data; length must be a multiple of 8 and at least 16."""
    if len(plaintext) < 16 or len(plaintext) % _SEMI:
        raise ValueError("plaintext must be >=16 bytes, multiple of 8")
    n = len(plaintext) // _SEMI
    a = _IV
    r = [plaintext[i * _SEMI : (i + 1) * _SEMI] for i in range(n)]
    for j in range(6):
        for i in range(n):
            b = _aes_block(kek, a + r[i], False)
            t = n * j + i + 1
            a = (int.from_bytes(b[:8], "big") ^ t).to_bytes(8, "big")
            r[i] = b[8:]
    return a + b"".join(r)


def unwrap(kek: bytes, ciphertext: bytes) -> bytes:
    """Unwrap; on integrity failure zeroize and raise, returning nothing."""
    if len(ciphertext) < 24 or len(ciphertext) % _SEMI:
        raise ValueError("ciphertext must be >=24 bytes, multiple of 8")
    n = len(ciphertext) // _SEMI - 1
    work = bytearray(ciphertext)
    a = bytes(work[:8])
    r = [bytes(work[(i + 1) * _SEMI : (i + 2) * _SEMI]) for i in range(n)]
    for j in range(5, -1, -1):
        for i in range(n - 1, -1, -1):
            t = n * j + i + 1
            a_xor = (int.from_bytes(a, "big") ^ t).to_bytes(8, "big")
            b = _aes_block(kek, a_xor + r[i], True)
            a, r[i] = b[:8], b[8:]
    if not hmac.compare_digest(a, _IV):
        for i in range(len(work)):
            work[i] = 0
        raise ValueError("integrity check failed")
    return b"".join(r)
