"""RFC 8410 X.509 algorithm-identifier checks (issue #27147).

For OIDs 1.3.101.110-113 (X25519, X448, Ed25519, Ed448) the
AlgorithmIdentifier parameters MUST be absent -- an explicit ASN.1 NULL
is a conformance failure, not an equivalent encoding -- and EdDSA
signatures are the raw ENC(R) || ENC(S) octet string carried directly
in the BIT STRING, never an inner DER SEQUENCE (RFC 8410 sections 3, 6).
Refs #21513, #18437, #20785.
Library module; no command line (operator-script contract #3352).
"""

from __future__ import annotations

ALGORITHMS = {
    "1.3.101.110": ("X25519", 32, None),
    "1.3.101.111": ("X448", 56, None),
    "1.3.101.112": ("Ed25519", 32, 64),
    "1.3.101.113": ("Ed448", 57, 114),
}
_OID_DER = {
    # 1.3.101.<n>: first arc byte 0x2b, then 101, then n.
    oid: bytes([0x06, 0x03, 0x2B, 0x65, int(oid.rsplit(".", 1)[1])])
    for oid in ALGORITHMS
}


def _read_tlv(data: bytes, offset: int) -> tuple[int, bytes, int]:
    if offset + 2 > len(data):
        raise ValueError("truncated DER")
    tag, length = data[offset], data[offset + 1]
    if length & 0x80:
        count = length & 0x7F
        if count == 0 or offset + 2 + count > len(data):
            raise ValueError("indefinite/oversized DER length not allowed")
        length = int.from_bytes(data[offset + 2 : offset + 2 + count], "big")
        start = offset + 2 + count
    else:
        start = offset + 2
    end = start + length
    if end > len(data):
        raise ValueError("DER length overruns input")
    return tag, data[start:end], end


def encode_algorithm_identifier(oid: str) -> bytes:
    """SEQUENCE { OID } with parameters absent, per RFC 8410 section 3."""
    if oid not in ALGORITHMS:
        raise ValueError(f"not an RFC 8410 OID: {oid}")
    body = _OID_DER[oid]
    return bytes([0x30, len(body)]) + body


def validate_algorithm_identifier(der: bytes) -> str:
    """Return the OID; reject any parameters, NULL included."""
    tag, body, end = _read_tlv(der, 0)
    if tag != 0x30 or end != len(der):
        raise ValueError("AlgorithmIdentifier must be one SEQUENCE")
    oid_tag, oid_body, oid_end = _read_tlv(body, 0)
    if oid_tag != 0x06:
        raise ValueError("AlgorithmIdentifier must start with an OID")
    for oid, encoded in _OID_DER.items():
        if body[:oid_end] == encoded:
            break
    else:
        raise ValueError("OID is not one of 1.3.101.110-113")
    if oid_end != len(body):
        params = body[oid_end:]
        if params == b"\x05\x00":
            raise ValueError(
                "explicit NULL parameters forbidden by RFC 8410; "
                "parameters MUST be absent"
            )
        raise ValueError("AlgorithmIdentifier parameters MUST be absent (RFC 8410)")
    return oid


def validate_signature_bit_string(der: bytes, oid: str) -> bytes:
    """Return raw ENC(R)||ENC(S); reject DER-wrapped or mis-sized input.

    The exact-length check is the discriminator: a DER SEQUENCE wrapping
    would make the content longer than 64 (Ed25519) / 114 (Ed448) octets,
    while a raw signature may legitimately start with byte 0x30.
    """
    if oid not in ALGORITHMS:
        raise ValueError(f"not an RFC 8410 OID: {oid}")
    name, _key_len, sig_len = ALGORITHMS[oid]
    if sig_len is None:
        raise ValueError(f"{name} is key agreement; it has no signature")
    tag, body, end = _read_tlv(der, 0)
    if tag != 0x03 or end != len(der):
        raise ValueError("signature must be one BIT STRING")
    if not body or body[0] != 0:
        raise ValueError("signature BIT STRING must have zero unused bits")
    signature = body[1:]
    if len(signature) != sig_len:
        raise ValueError(
            f"{name} signature must be {sig_len} raw octets "
            f"ENC(R)||ENC(S), got {len(signature)} "
            "(an inner DER SEQUENCE is forbidden by RFC 8410 section 6)"
        )
    return signature


def validate_subject_public_key(der: bytes, oid: str) -> bytes:
    """Return the raw public key; check BIT STRING form and exact length."""
    if oid not in ALGORITHMS:
        raise ValueError(f"not an RFC 8410 OID: {oid}")
    name, key_len, _sig_len = ALGORITHMS[oid]
    tag, body, end = _read_tlv(der, 0)
    if tag != 0x03 or end != len(der):
        raise ValueError("subjectPublicKey must be one BIT STRING")
    if not body or body[0] != 0:
        raise ValueError("subjectPublicKey BIT STRING must have zero unused bits")
    if len(body) - 1 != key_len:
        raise ValueError(f"{name} public key must be {key_len} octets")
    return body[1:]
