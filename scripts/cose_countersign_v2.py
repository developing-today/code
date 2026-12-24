#!/usr/bin/env python3
"""COSE countersignature version 2 checks (RFC 9338, issue #27002).

Deterministic structure building plus placement/policy validation:
unprotected header labels 11 (Countersignature v2) and 12
(Countersignature0 v2) carry the countersignatures; placing them in the
protected bucket is rejected, and policy refuses short-tag MAC and
encrypted countersignatures.
"""

import sys

COUNTERSIGNATURE_V2 = 11
COUNTERSIGNATURE0_V2 = 12
MIN_MAC_TAG_BITS = 128


def countersign_structure(
    body_protected, sign_protected, external_aad, payload, abbreviated=False
):
    """Build the RFC 9338 Countersign_structure to be signed/MACed."""
    for name, value in (
        ("body_protected", body_protected),
        ("external_aad", external_aad),
        ("payload", payload),
    ):
        if not isinstance(value, (bytes, bytearray)):
            raise TypeError(f"{name} must be bytes")
    if abbreviated:
        return [
            "Countersignature0",
            bytes(body_protected),
            bytes(external_aad),
            bytes(payload),
        ]
    if not isinstance(sign_protected, (bytes, bytearray)):
        raise TypeError("sign_protected must be bytes")
    return [
        "Countersignature",
        bytes(body_protected),
        bytes(sign_protected),
        bytes(external_aad),
        bytes(payload),
    ]


def validate_countersignatures(
    protected, unprotected, *, mac_tag_bits=None, encrypted=False
):
    """Return findings; empty means placement and policy pass."""
    findings = []
    protected = protected or {}
    unprotected = unprotected or {}
    for label in (COUNTERSIGNATURE_V2, COUNTERSIGNATURE0_V2):
        if label in protected:
            findings.append(
                f"countersignature label {label} in protected header: "
                "RFC 9338 places labels 11/12 in the unprotected bucket"
            )
    full = unprotected.get(COUNTERSIGNATURE_V2)
    if full is not None:
        if not (
            isinstance(full, (list, tuple))
            and len(full) == 3
            and isinstance(full[0], (bytes, bytearray))
            and isinstance(full[1], dict)
            and isinstance(full[2], (bytes, bytearray))
        ):
            findings.append(
                "Countersignature v2 (label 11) must be "
                "[protected: bstr, unprotected: map, signature: bstr]"
            )
        elif not full[2]:
            findings.append("Countersignature v2 signature is empty")
    zero = unprotected.get(COUNTERSIGNATURE0_V2)
    if zero is not None:
        if not isinstance(zero, (bytes, bytearray)):
            findings.append("Countersignature0 v2 (label 12) must be a bstr signature")
        elif not zero:
            findings.append("Countersignature0 v2 signature is empty")
    if full is None and zero is None:
        findings.append(
            "no countersignature v2 present (labels 11/12 "
            "absent from unprotected header)"
        )
    if mac_tag_bits is not None and mac_tag_bits < MIN_MAC_TAG_BITS:
        findings.append(
            f"short-tag MAC countersignature refused: tag is "
            f"{mac_tag_bits} bits, policy minimum is {MIN_MAC_TAG_BITS}"
        )
    if encrypted:
        findings.append("encrypted countersignature refused by policy")
    return findings


def self_check():
    assert countersign_structure(b"\xa1", b"\xa1", b"", b"pay")[0] == "Countersignature"
    assert (
        countersign_structure(b"\xa1", None, b"", b"pay", abbreviated=True)[0]
        == "Countersignature0"
    )
    assert validate_countersignatures({}, {11: [b"\xa1", {}, b"\x01\x02"]}) == []
    assert validate_countersignatures({11: [b"\xa1", {}, b"\x01"]}, {})
    return True


if __name__ == "__main__":
    if "--self-check" in sys.argv:
        self_check()
        print("cose_countersign_v2 self-check ok")
