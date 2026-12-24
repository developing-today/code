#!/usr/bin/env python3
"""SHA-2 padding / IV and HKDF conformance vectors (issue #27413).

RFC 6234 (SHA-224/256/384/512) padding is big-endian: a 0x80 byte,
zero bytes, then the message bit-length as a 64-bit (224/256) or
128-bit (384/512) big-endian integer, filling to a whole number of
64-byte (224/256) or 128-byte (384/512) blocks. The interesting
boundaries are where the length field just fits or just spills into
an extra block (55/56 bytes for 64-byte blocks, 111/112 for 128).

SHA-224 and SHA-384 are not truncations of SHA-256/SHA-512 with the
same IV: each has its own distinct initial value, pinned here.

HKDF (RFC 5869) extract/expand is implemented over HMAC-SHA-256 and
checked against the RFC's test case 1.
"""

from __future__ import annotations

import hashlib
import hmac

# variant -> (block bytes, length-field bytes, digest bytes)
_VARIANTS = {
    "sha224": (64, 8, 28),
    "sha256": (64, 8, 32),
    "sha384": (128, 16, 48),
    "sha512": (128, 16, 64),
}

INITIAL_VALUES: dict[str, tuple[int, ...]] = {
    "sha224": (
        0xC1059ED8,
        0x367CD507,
        0x3070DD17,
        0xF70E5939,
        0xFFC00B31,
        0x68581511,
        0x64F98FA7,
        0xBEFA4FA4,
    ),
    "sha256": (
        0x6A09E667,
        0xBB67AE85,
        0x3C6EF372,
        0xA54FF53A,
        0x510E527F,
        0x9B05688C,
        0x1F83D9AB,
        0x5BE0CD19,
    ),
    "sha384": (
        0xCBBB9D5DC1059ED8,
        0x629A292A367CD507,
        0x9159015A3070DD17,
        0x152FECD8F70E5939,
        0x67332667FFC00B31,
        0x8EB44A8768581511,
        0xDB0C2E0D64F98FA7,
        0x47B5481DBEFA4FA4,
    ),
    "sha512": (
        0x6A09E667F3BCC908,
        0xBB67AE8584CAA73B,
        0x3C6EF372FE94F82B,
        0xA54FF53A5F1D36F1,
        0x510E527FADE682D1,
        0x9B05688C2B3E6C1F,
        0x1F83D9ABFB41BD6B,
        0x5BE0CD19137E2179,
    ),
}

# RFC 6234 / FIPS 180-4 example digests for "abc".
ABC_DIGESTS = {
    "sha224": "23097d223405d8228642a477bda255b32aadbce4bda0b3f7e36c9da7",
    "sha256": "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
    "sha384": (
        "cb00753f45a35e8bb5a03d699ac65007272c32ab0eded1631a8b605a43ff5bed"
        "8086072ba1e7cc2358baeca134c825a7"
    ),
    "sha512": (
        "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a"
        "2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f"
    ),
}


def _params(variant: str) -> tuple[int, int, int]:
    try:
        return _VARIANTS[variant]
    except KeyError:
        raise ValueError(f"unknown SHA-2 variant: {variant!r}") from None


def make_padding(message_len: int, variant: str) -> bytes:
    """Return the RFC 6234 padding appended to a message of this length."""
    if message_len < 0:
        raise ValueError("message_len must be non-negative")
    block, length_field, _ = _params(variant)
    # 0x80, then zeros until the length field lands at a block end.
    after_one = (message_len + 1) % block
    zeros = (block - length_field - after_one) % block
    bit_length = message_len * 8
    return b"\x80" + b"\x00" * zeros + bit_length.to_bytes(length_field, "big")


def padded_length(message_len: int, variant: str) -> int:
    return message_len + len(make_padding(message_len, variant))


def padding_boundary_lengths(variant: str) -> list[int]:
    """Lengths straddling the one-block / two-block padding spill."""
    block, length_field, _ = _params(variant)
    edge = block - length_field - 1  # longest message padding into one block
    return [
        0,
        1,
        edge - 1,
        edge,
        edge + 1,
        block - 1,
        block,
        block + 1,
        2 * block - length_field - 1,
        2 * block - length_field,
    ]


def check_padding(variant: str) -> list[str]:
    """Verify padding shape at every boundary length for a variant."""
    block, length_field, _ = _params(variant)
    findings: list[str] = []
    for length in padding_boundary_lengths(variant):
        padding = make_padding(length, variant)
        total = length + len(padding)
        if total % block != 0:
            findings.append(
                f"{variant} len={length}: padded to {total}, not a block multiple"
            )
        if padding[0] != 0x80:
            findings.append(f"{variant} len={length}: padding does not start with 0x80")
        if any(padding[1:-length_field]):
            findings.append(f"{variant} len={length}: padding zero-fill is not zero")
        encoded = int.from_bytes(padding[-length_field:], "big")
        if encoded != length * 8:
            findings.append(
                f"{variant} len={length}: length field is {encoded} bits, "
                f"expected {length * 8} (big-endian)"
            )
    return findings


def check_initial_values() -> list[str]:
    """SHA-224/384 IVs must differ from SHA-256/512 IVs (not truncations)."""
    findings: list[str] = []
    if INITIAL_VALUES["sha224"] == INITIAL_VALUES["sha256"]:
        findings.append("sha224 IV equals sha256 IV; they are distinct constants")
    if INITIAL_VALUES["sha384"] == INITIAL_VALUES["sha512"]:
        findings.append("sha384 IV equals sha512 IV; they are distinct constants")
    for variant, words in INITIAL_VALUES.items():
        block, _, digest = _params(variant)
        word_bytes = 4 if block == 64 else 8
        if len(words) != 8:
            findings.append(f"{variant}: IV has {len(words)} words, expected 8")
        if any(word >= 1 << (8 * word_bytes) for word in words):
            findings.append(f"{variant}: IV word wider than {word_bytes} bytes")
        if digest > 8 * word_bytes:
            findings.append(f"{variant}: digest wider than the IV state")
    return findings


def check_abc_digests() -> list[str]:
    findings: list[str] = []
    for variant, expected in ABC_DIGESTS.items():
        actual = hashlib.new(variant, b"abc").hexdigest()
        if actual != expected:
            findings.append(f'{variant}("abc") = {actual}, expected {expected}')
    return findings


def hkdf_extract(salt: bytes, ikm: bytes, hash_name: str = "sha256") -> bytes:
    if not salt:
        salt = bytes(hashlib.new(hash_name).digest_size)
    return hmac.new(salt, ikm, hash_name).digest()


def hkdf_expand(
    prk: bytes, info: bytes, length: int, hash_name: str = "sha256"
) -> bytes:
    hash_len = hashlib.new(hash_name).digest_size
    if length > 255 * hash_len:
        raise ValueError(f"HKDF output length {length} exceeds 255*HashLen")
    okm = b""
    block = b""
    counter = 1
    while len(okm) < length:
        block = hmac.new(prk, block + info + bytes([counter]), hash_name).digest()
        okm += block
        counter += 1
    return okm[:length]


def hkdf(
    ikm: bytes, salt: bytes, info: bytes, length: int, hash_name: str = "sha256"
) -> bytes:
    return hkdf_expand(hkdf_extract(salt, ikm, hash_name), info, length, hash_name)


# RFC 5869 test case 1 (SHA-256).
RFC5869_CASE1 = {
    "ikm": bytes.fromhex("0b" * 22),
    "salt": bytes.fromhex("000102030405060708090a0b0c"),
    "info": bytes.fromhex("f0f1f2f3f4f5f6f7f8f9"),
    "length": 42,
    "prk": "077709362c2e32df0ddc3f0dc47bba6390b6c73bb50f9c3122ec844ad7c2b3e5",
    "okm": (
        "3cb25f25faacd57a90434f64d0362f2a2d2d0a90cf1a5a4c5db02d56ecc4c5"
        "bf34007208d5b887185865"
    ),
}


def check_hkdf_case1() -> list[str]:
    case = RFC5869_CASE1
    findings: list[str] = []
    prk = hkdf_extract(case["salt"], case["ikm"])
    if prk.hex() != case["prk"]:
        findings.append(f"HKDF PRK {prk.hex()} != RFC 5869 {case['prk']}")
    okm = hkdf(case["ikm"], case["salt"], case["info"], case["length"])
    if okm.hex() != case["okm"]:
        findings.append(f"HKDF OKM {okm.hex()} != RFC 5869 {case['okm']}")
    return findings


def check_all() -> list[str]:
    findings: list[str] = []
    for variant in _VARIANTS:
        findings.extend(check_padding(variant))
    findings.extend(check_initial_values())
    findings.extend(check_abc_digests())
    findings.extend(check_hkdf_case1())
    return findings


def main() -> int:
    findings = check_all()
    for finding in findings:
        print(finding)
    print("sha2-hkdf-vectors: ok" if not findings else "sha2-hkdf-vectors: findings")
    return 0 if not findings else 1


if __name__ == "__main__":
    raise SystemExit(main())
