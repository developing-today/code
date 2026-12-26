#!/usr/bin/env python3
"""JWT verifier alg-allowlist guard (#24737, RFC 8725).

Pure audit over declared JWT verifiers: an explicit non-empty
algorithm allowlist bound to the key type, ``alg: none`` never
allowed, no RS256-to-HS256 key-type confusion, expected ``typ``
pinned, nested JWS/JWE layers validated, unknown ``crit``
rejected, ``exp`` required, and bounded clock leeway.
Returns finding strings.
"""

FAMILIES = {
    "HS256": "hmac",
    "HS384": "hmac",
    "HS512": "hmac",
    "RS256": "rsa",
    "RS384": "rsa",
    "RS512": "rsa",
    "PS256": "rsa",
    "PS384": "rsa",
    "PS512": "rsa",
    "ES256": "ec",
    "ES384": "ec",
    "ES512": "ec",
    "EdDSA": "eddsa",
}
MAX_LEEWAY = 300


def audit(verifiers):
    findings = []
    for v in verifiers:
        name = v.get("name", "<unnamed>")
        algs = v.get("allowed_algs") or []
        if not algs:
            findings.append(f"{name}: empty/missing JWT alg allowlist")
        if any(a.lower() == "none" for a in algs):
            findings.append(f"{name}: alg 'none' in allowlist")
        key_type = (v.get("key_type") or "").lower()
        for a in algs:
            fam = FAMILIES.get(a)
            if fam is None and a.lower() != "none":
                findings.append(f"{name}: unknown JWT alg {a!r}")
            elif fam and key_type and fam != key_type:
                findings.append(
                    f"{name}: alg {a} ({fam}) does not match key type "
                    f"{key_type!r} (key-type confusion)"
                )
        fams = {FAMILIES[a] for a in algs if a in FAMILIES}
        if len(fams) > 1:
            findings.append(
                f"{name}: allowlist mixes key families {sorted(fams)}; "
                "bind one verifier to one key type"
            )
        if not v.get("expected_typ"):
            findings.append(f"{name}: expected typ not pinned")
        if v.get("nested") and not v.get("nested_validated"):
            findings.append(f"{name}: nested JWS/JWE layers not validated")
        if not v.get("reject_unknown_crit", True):
            findings.append(f"{name}: unknown crit header not rejected")
        if not v.get("require_exp", True):
            findings.append(f"{name}: exp claim not required")
        leeway = v.get("leeway_seconds")
        if leeway is not None and not (0 <= leeway <= MAX_LEEWAY):
            findings.append(f"{name}: clock leeway {leeway}s outside 0..{MAX_LEEWAY}")
        if v.get("kid_trusted_as_path"):
            findings.append(f"{name}: kid trusted as a filesystem path")
    return findings


def _self_check():
    good = [
        {
            "name": "oidc",
            "allowed_algs": ["RS256"],
            "key_type": "rsa",
            "expected_typ": "JWT",
            "leeway_seconds": 60,
        }
    ]
    assert audit(good) == [], audit(good)
    assert audit([{"name": "x", "allowed_algs": ["none"]}])
    print("jwt_alg_allowlist_guard self-check ok")


if __name__ == "__main__":
    _self_check()
