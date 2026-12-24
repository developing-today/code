#!/usr/bin/env python3
"""PKCS #12 PBMAC1 validation per RFC 9879 (issue #26993).

RFC 9879 (obsoleting RFC 9579) requires PBMAC1 passwords to be UTF-8
encoded with no NULL terminator and no BOM, rejects SHA-1 and other
<=160-bit digests, and its Appendix A negative vectors must fail
integrity verification. This module encodes those rules plus a
PBKDF2/HMAC verifier so negative vectors can be checked directly.
"""
import hashlib
import hmac
import sys

_DIGESTS = {"sha256": 256, "sha384": 384, "sha512": 512,
            "sha224": 224, "sha1": 160, "md5": 128}
MIN_ITERATIONS = 10000


def encode_password(password):
    """Encode a PBMAC1 password exactly as RFC 9879 requires."""
    if not isinstance(password, str):
        raise TypeError("password must be str")
    if password.startswith("\ufeff"):
        raise ValueError("password must not carry a BOM (RFC 9879)")
    if "\x00" in password:
        raise ValueError("password must not contain a NULL terminator "
                         "(RFC 9879)")
    if password == "":
        raise ValueError("empty password is not a usable PBMAC1 password")
    return password.encode("utf-8")


def validate_params(digest, iterations, key_length=None):
    """Return findings for PBMAC1 parameters; empty means acceptable."""
    findings = []
    name = str(digest).lower().replace("-", "")
    bits = _DIGESTS.get(name)
    if bits is None:
        findings.append(f"unknown PBMAC1 digest {digest!r}")
    elif bits <= 160:
        findings.append(
            f"PBMAC1 digest {digest} is {bits}-bit: SHA-1 and other "
            "<=160-bit digests are rejected (RFC 9879)")
    if not isinstance(iterations, int) or isinstance(iterations, bool) \
            or iterations <= 0:
        findings.append("PBMAC1 iteration count must be a positive integer")
    elif iterations < MIN_ITERATIONS:
        findings.append(
            f"PBMAC1 iteration count {iterations} below policy minimum "
            f"{MIN_ITERATIONS}")
    if key_length is not None and bits is not None \
            and key_length * 8 < bits:
        findings.append(
            f"PBMAC1 key length {key_length} bytes truncates the "
            f"{bits}-bit MAC below digest size")
    return findings


def derive_key(password, salt, iterations, digest="sha256",
               key_length=None):
    name = str(digest).lower().replace("-", "")
    if validate_params(name, iterations, key_length):
        raise ValueError("; ".join(validate_params(name, iterations,
                                                   key_length)))
    dklen = key_length or (_DIGESTS[name] // 8)
    return hashlib.pbkdf2_hmac(name, encode_password(password), salt,
                               iterations, dklen=dklen)


def verify_pbmac1(password, salt, iterations, data, expected_mac,
                  digest="sha256", key_length=None):
    """True only if HMAC over `data` with the derived key matches."""
    name = str(digest).lower().replace("-", "")
    try:
        key = derive_key(password, salt, iterations, name, key_length)
    except (TypeError, ValueError):
        return False
    mac = hmac.new(key, data, name).digest()
    return hmac.compare_digest(mac, expected_mac)


def self_check():
    assert encode_password("päss") == "päss".encode("utf-8")
    salt, data = b"\x01" * 16, b"authenticated-safe"
    key = derive_key("correct horse", salt, MIN_ITERATIONS)
    mac = hmac.new(key, data, "sha256").digest()
    assert verify_pbmac1("correct horse", salt, MIN_ITERATIONS, data, mac)
    assert not verify_pbmac1("wrong", salt, MIN_ITERATIONS, data, mac)
    assert validate_params("sha1", MIN_ITERATIONS)
    return True


if __name__ == "__main__":
    if "--self-check" in sys.argv:
        self_check()
        print("pkcs12_pbmac1_rfc9879 self-check ok")
