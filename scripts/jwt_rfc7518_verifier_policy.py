#!/usr/bin/env python3
"""RFC 7518 JWT verifier startup validation & alg pinning (#25819).

A JWT verifier must validate its key set at startup, not discover
weak or ambiguous keys at request time: reject ``alg: none``,
enforce minimum key sizes (>= 256-bit HMAC secrets, >= 2048-bit RSA
moduli, named EC curves only), and pin exactly one algorithm per
JWKS ``kid`` so an attacker cannot confuse the verifier into treating
an RSA public key as an HMAC secret (or downgrading RS256 to HS256).
Symmetric and asymmetric algorithms must never share a kid, and a
token header whose alg differs from the pinned alg for its kid is
rejected before any signature check.
"""

import sys

# alg -> (family, minimum key bits or required curve)
ALGORITHMS = {
    "HS256": ("oct", 256),
    "HS384": ("oct", 384),
    "HS512": ("oct", 512),
    "RS256": ("RSA", 2048),
    "RS384": ("RSA", 2048),
    "RS512": ("RSA", 2048),
    "PS256": ("RSA", 2048),
    "PS384": ("RSA", 2048),
    "PS512": ("RSA", 2048),
    "ES256": ("EC", "P-256"),
    "ES384": ("EC", "P-384"),
    "ES512": ("EC", "P-521"),
    "EdDSA": ("OKP", "Ed25519"),
}
# RFC 7518 Section 3.2: HMAC key at least the hash output size; the
# table above already encodes that per-alg floor.


def validate_key(key):
    """One JWKS key: {"kid", "kty", "alg", "key_bits"|"curve"}."""
    errors = []
    kid = key.get("kid")
    if not kid:
        errors.append("JWKS key without kid cannot be alg-pinned")
    alg = key.get("alg")
    if alg is None:
        errors.append(f"key {kid!r} has no pinned alg; pin one alg per kid")
        return errors
    if alg == "none":
        errors.append(f"key {kid!r}: alg 'none' is never acceptable")
        return errors
    if alg not in ALGORITHMS:
        errors.append(f"key {kid!r}: unknown alg {alg!r}")
        return errors
    family, requirement = ALGORITHMS[alg]
    if key.get("kty") != family:
        errors.append(
            f"key {kid!r}: kty {key.get('kty')!r} does not match alg "
            f"{alg} family {family!r} (algorithm confusion)"
        )
        return errors
    if family in ("oct", "RSA"):
        bits = key.get("key_bits")
        if not isinstance(bits, int) or bits < requirement:
            errors.append(
                f"key {kid!r}: {alg} needs >= {requirement}-bit key, got {bits!r}"
            )
    else:
        if key.get("curve") != requirement:
            errors.append(
                f"key {kid!r}: {alg} requires curve {requirement}, "
                f"got {key.get('curve')!r}"
            )
    return errors


def validate_key_set(keys):
    """Startup validation of the whole JWKS: every key valid, kids
    unique, and no kid pinned to more than one alg."""
    errors = []
    if not keys:
        return [
            "empty JWKS: verifier would accept nothing or, worse, "
            "fall back to an unpinned path"
        ]
    by_kid = {}
    for key in keys:
        errors += validate_key(key)
        kid = key.get("kid")
        if kid in by_kid and by_kid[kid] != key.get("alg"):
            errors.append(
                f"kid {kid!r} pinned to both {by_kid[kid]!r} and "
                f"{key.get('alg')!r}; one alg per kid"
            )
        elif kid in by_kid:
            errors.append(f"duplicate kid {kid!r} in JWKS")
        by_kid[kid] = key.get("alg")
    families = {ALGORITHMS[k["alg"]][0] for k in keys if k.get("alg") in ALGORITHMS}
    if "oct" in families and families & {"RSA", "EC", "OKP"}:
        # Not an error by itself -- but only safe because each kid is
        # pinned; surface it so operators confirm it is intentional.
        errors.append(
            "JWKS mixes symmetric (oct) and asymmetric keys; confirm "
            "every kid is alg-pinned (confusion risk)"
        )
    return errors


def check_token_header(header, keys):
    """Pre-signature header check against the pinned key set."""
    errors = []
    alg = header.get("alg")
    if alg == "none":
        return ["token alg 'none' rejected"]
    kid = header.get("kid")
    if not kid:
        return ["token without kid cannot be matched to a pinned key"]
    pinned = {k.get("kid"): k.get("alg") for k in keys}
    if kid not in pinned:
        errors.append(f"unknown kid {kid!r}")
    elif pinned[kid] != alg:
        errors.append(
            f"token alg {alg!r} != pinned alg {pinned[kid]!r} for "
            f"kid {kid!r}; rejected before signature check"
        )
    if header.get("typ") not in (None, "JWT", "at+jwt"):
        errors.append(f"unexpected typ {header.get('typ')!r}")
    return errors


def _self_check():
    keys = [
        {"kid": "rsa-1", "kty": "RSA", "alg": "RS256", "key_bits": 3072},
        {"kid": "ec-1", "kty": "EC", "alg": "ES256", "curve": "P-256"},
    ]
    assert validate_key_set(keys) == []
    assert check_token_header({"alg": "RS256", "kid": "rsa-1"}, keys) == []
    # Downgrade/confusion attempts.
    assert check_token_header({"alg": "HS256", "kid": "rsa-1"}, keys)
    assert check_token_header({"alg": "none", "kid": "rsa-1"}, keys)
    assert validate_key({"kid": "h", "kty": "oct", "alg": "HS256", "key_bits": 128})
    assert validate_key({"kid": "r", "kty": "RSA", "alg": "RS256", "key_bits": 1024})
    assert validate_key_set(
        keys + [{"kid": "rsa-1", "kty": "oct", "alg": "HS256", "key_bits": 256}]
    )
    print("jwt_rfc7518_verifier_policy self-check ok")


if __name__ == "__main__":
    _self_check()
    sys.exit(0)
