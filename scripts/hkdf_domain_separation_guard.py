#!/usr/bin/env python3
"""HKDF domain-separation guard (#23709).

Pure audit over a declared inventory of HKDF derivation sites.
Every site must carry an explicit, structured, unique ``info``
label (RFC 5869 domain separation), Extract must be called as
HKDF-Extract(salt, IKM) -- never swapped -- and password hashing
must use Argon2id, never HKDF.  Returns finding strings; an empty
list means the inventory is clean.
"""

import re

GENERIC_INFO = {"key", "secret", "hkdf", "derived", "encryption", "info"}
MAX_OUTPUT = 255 * 32  # RFC 5869: L <= 255 * HashLen (SHA-256)


def audit(sites):
    findings = []
    seen_info = {}
    for s in sites:
        name = s.get("name", "<unnamed>")
        info = s.get("info") or ""
        if not info.strip():
            findings.append(f"{name}: empty/missing HKDF info label")
        elif info.strip().lower() in GENERIC_INFO:
            findings.append(f"{name}: generic HKDF info label {info!r}")
        elif not re.search(r"[/:._-]", info):
            findings.append(
                f"{name}: HKDF info {info!r} is not structured "
                "(want e.g. 'app/purpose/v1')"
            )
        if info:
            prior = seen_info.get(info)
            if prior and prior != s.get("purpose"):
                findings.append(
                    f"{name}: HKDF info {info!r} reused across "
                    f"purposes {prior!r} and {s.get('purpose')!r}"
                )
            seen_info.setdefault(info, s.get("purpose"))
        if s.get("extract_order") not in (None, "salt,ikm"):
            findings.append(
                f"{name}: HKDF-Extract argument order "
                f"{s.get('extract_order')!r} != 'salt,ikm' (RFC 5869)"
            )
        if (s.get("hash") or "sha256").lower() not in (
            "sha256",
            "sha-256",
            "sha384",
            "sha-384",
            "sha512",
            "sha-512",
        ):
            findings.append(f"{name}: weak/unknown HKDF hash {s.get('hash')!r}")
        length = s.get("output_len")
        if length is not None and not (0 < length <= MAX_OUTPUT):
            findings.append(f"{name}: HKDF output_len {length} outside 1..{MAX_OUTPUT}")
        purpose = (s.get("purpose") or "").lower()
        if "password" in purpose and (s.get("kdf") or "hkdf").lower() != "argon2id":
            findings.append(
                f"{name}: password hashing must use Argon2id, "
                f"not {(s.get('kdf') or 'hkdf')!r}"
            )
        if s.get("info_contains_secret"):
            findings.append(f"{name}: HKDF info label contains secret material")
        if s.get("salt_reused_as_ikm"):
            findings.append(f"{name}: HKDF salt reused as IKM")
    return findings


def _self_check():
    good = [
        {
            "name": "a",
            "info": "id/envelope/v1",
            "purpose": "envelope",
            "extract_order": "salt,ikm",
            "hash": "sha256",
            "output_len": 32,
        }
    ]
    assert audit(good) == [], audit(good)
    assert audit([{"name": "b", "info": "", "purpose": "x"}])
    print("hkdf_domain_separation_guard self-check ok")


if __name__ == "__main__":
    _self_check()
