#!/usr/bin/env python3
"""CMS KEMRecipientInfo (RFC 9629) readiness & kekLength validation audit (#26941).

No code path in this repo parses/produces CMS EnvelopedData today (audit
2026-12-17). This module is the gate for when one appears: it validates a
decoded KEMRecipientInfo description and scans dependency/source inventories
for CMS implementations that would need the check wired in.

RFC 9629 KEMRecipientInfo ::= SEQUENCE { version CMSVersion (0),
  rid RecipientIdentifier, kem KeyEncapsulationMechanism,
  kemct OCTET STRING, kdf KeyDerivationAlgorithm OPTIONAL,
  kekLength INTEGER (1..MAX), ukm [0] EXPLICIT UserKeyingMaterial OPTIONAL,
  encryptedKey EncryptedKey }
kekLength is the length, in octets, of the key-encryption key the KDF must
output; it MUST match the key size of the key-wrap algorithm in
RecipientEncryptedKeys / content-encryption usage, or unwrapping fails (or,
worse, a truncated KEK is silently used by a lax implementation).
"""

from __future__ import annotations

# Key-wrap / KEK algorithm -> required KEK length in octets.
KEK_LENGTHS = {
    "id-aes128-wrap": 16,
    "id-aes192-wrap": 24,
    "id-aes256-wrap": 32,
    "id-aes128-wrap-pad": 16,
    "id-aes192-wrap-pad": 24,
    "id-aes256-wrap-pad": 32,
    "id-alg-CMS3DES-wrap": 24,
    "id-alg-CMSRC2-wrap": None,  # variable: must be explicit
}
# Crates/libs whose presence means CMS parsing exists and must be audited.
CMS_MARKERS = (
    "cms",
    "pkcs7",
    "openssl::cms",
    "openssl::pkcs7",
    "KEMRecipientInfo",
    "kekLength",
    "ori-kem",
    "OtherRecipientInfo",
)
# Related-but-not-CMS: certificates / HPKE / raw KEM. Not findings by themselves.
BENIGN = ("x509-cert", "openssl::pkcs12", "ml-kem", "kem", "hpke")


def validate_kem_recipient(info: dict) -> list[str]:
    """Return findings for one decoded KEMRecipientInfo; empty = sound."""
    out = []
    if info.get("version") != 0:
        out.append(
            f"version must be 0 for KEMRecipientInfo, got {info.get('version')!r}"
        )
    for field in ("rid", "kem", "kemct", "encrypted_key"):
        if not info.get(field):
            out.append(f"missing required field: {field}")
    kek_len = info.get("kek_length")
    if not isinstance(kek_len, int) or isinstance(kek_len, bool):
        out.append(f"kekLength must be an INTEGER, got {kek_len!r}")
        return out
    if kek_len < 1:
        out.append(
            f"kekLength must be >= 1 octet (RFC 9629 INTEGER (1..MAX)), got {kek_len}"
        )
    wrap = info.get("key_wrap_algorithm")
    if wrap is None:
        out.append("key-wrap algorithm unknown: cannot verify kekLength against it")
    elif wrap not in KEK_LENGTHS:
        out.append(f"unrecognised key-wrap algorithm {wrap!r}: kekLength unverifiable")
    elif KEK_LENGTHS[wrap] is not None and kek_len != KEK_LENGTHS[wrap]:
        out.append(
            f"kekLength {kek_len} != {wrap} key size {KEK_LENGTHS[wrap]} octets: "
            "KDF output would not match the wrap key (reject, do not truncate/pad)"
        )
    if kek_len > 64:
        out.append(
            f"kekLength {kek_len} implausibly large (>64 octets): refuse before KDF"
        )
    if info.get("kdf") is None and not info.get("kdf_default_agreed"):
        out.append(
            "kdf absent and no default agreed with the KEM: derivation undefined"
        )
    kemct = info.get("kemct")
    expected = info.get("kem_ciphertext_length")
    if isinstance(kemct, (bytes, bytearray)) and expected and len(kemct) != expected:
        out.append(f"kemct length {len(kemct)} != KEM ciphertext length {expected}")
    return out


def audit_inventory(names: list[str]) -> dict:
    """Classify dependency/source names: CMS present => audit required."""
    cms = sorted(
        {
            n
            for n in names
            if any(m == n or m in n for m in CMS_MARKERS) and n not in BENIGN
        }
    )
    benign = sorted({n for n in names if n in BENIGN})
    return {
        "cms_present": bool(cms),
        "cms_markers": cms,
        "benign_related": benign,
        "disposition": (
            "audit-required: wire validate_kem_recipient into the CMS "
            "parse path and check kekLength vs key-wrap size"
            if cms
            else "no-action: no CMS KEMRecipientInfo path; re-audit if one lands"
        ),
    }


def _self_check() -> None:
    good = {
        "version": 0,
        "rid": "skid:01",
        "kem": "id-alg-ml-kem-768",
        "kemct": b"\x00" * 1088,
        "kem_ciphertext_length": 1088,
        "kdf": "id-hkdf-with-sha256",
        "kek_length": 32,
        "key_wrap_algorithm": "id-aes256-wrap",
        "encrypted_key": b"\x01" * 40,
    }
    assert validate_kem_recipient(good) == [], validate_kem_recipient(good)
    bad = dict(good, kek_length=16)
    assert any("kekLength 16" in f for f in validate_kem_recipient(bad))
    assert audit_inventory(["x509-cert", "ml-kem", "hpke"])["cms_present"] is False
    assert audit_inventory(["cms"])["cms_present"] is True
    print("cms_kem_recipient_audit self-check ok")


if __name__ == "__main__":
    _self_check()
