"""RFC 8619 HKDF-SHA256/384/512 OID checks (#27156).

Oracle: RFC 8619.  The AlgorithmIdentifier parameters for these OIDs
MUST be absent (explicit NULL is rejected), and the KDF hash strength
must pair with the CMS security level it protects.
"""

# id-alg-hkdf-with-sha{256,384,512}: 1.2.840.113549.1.9.16.3.{28,29,30}
HKDF_OIDS = {
    "1.2.840.113549.1.9.16.3.28": ("HKDF-SHA256", 256),
    "1.2.840.113549.1.9.16.3.29": ("HKDF-SHA384", 384),
    "1.2.840.113549.1.9.16.3.30": ("HKDF-SHA512", 512),
}

ABSENT = None
EXPLICIT_NULL = "NULL"


def check_algorithm_identifier(oid, parameters=ABSENT):
    """Return errors for one AlgorithmIdentifier (empty means conforming)."""
    if oid not in HKDF_OIDS:
        return [f"unknown HKDF OID {oid!r}"]
    if parameters is EXPLICIT_NULL:
        return [
            f"{HKDF_OIDS[oid][0]}: parameters must be absent, "
            "explicit NULL is not permitted (RFC 8619)"
        ]
    if parameters is not ABSENT:
        return [f"{HKDF_OIDS[oid][0]}: parameters must be absent, got {parameters!r}"]
    return []


def check_security_pairing(oid, security_level_bits):
    """Hash output must be at least twice the security level in bits.

    SHA-256 pairs with 128-bit security, SHA-384 with 192, SHA-512
    with 256; a weaker hash under a stronger key-wrap/KEM level is an
    error, a stronger hash is acceptable.
    """
    if oid not in HKDF_OIDS:
        return [f"unknown HKDF OID {oid!r}"]
    if (
        not isinstance(security_level_bits, int)
        or isinstance(security_level_bits, bool)
        or security_level_bits <= 0
    ):
        raise ValueError("security_level_bits must be a positive integer")
    name, hash_bits = HKDF_OIDS[oid]
    if hash_bits < 2 * security_level_bits:
        return [
            f"{name} ({hash_bits}-bit hash) is too weak for "
            f"{security_level_bits}-bit security level"
        ]
    return []
