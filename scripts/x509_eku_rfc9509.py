#!/usr/bin/env python3
"""X.509 EKU validator profile for RFC 9509 OIDs (#27138).

RFC 9509 defines, under id-kp = 1.3.6.1.5.5.7.3:
  id-kp-jwt                    .37  JWS: digitalSignature/nonRepudiation,
                                    JWE: keyEncipherment
  id-kp-httpContentEncrypt     .38  keyEncipherment
  id-kp-oauthAccessTokenSigning .39 digitalSignature/nonRepudiation

A certificate claiming one of these purposes must carry an explicit EKU
extension naming it (missing EKU means "all purposes" in RFC 5280, which
is exactly what this profile refuses), must not use anyExtendedKeyUsage
(2.5.29.37.0), and its keyUsage bits must match the purpose.
"""

import sys

ID_KP = "1.3.6.1.5.5.7.3"
ANY_EKU = "2.5.29.37.0"
PURPOSES = {
    "id-kp-jwt": {
        "oid": f"{ID_KP}.37",
        "key_usage_any_of": {"digitalSignature", "nonRepudiation", "keyEncipherment"},
    },
    "id-kp-httpContentEncrypt": {
        "oid": f"{ID_KP}.38",
        "key_usage_any_of": {"keyEncipherment"},
    },
    "id-kp-oauthAccessTokenSigning": {
        "oid": f"{ID_KP}.39",
        "key_usage_any_of": {"digitalSignature", "nonRepudiation"},
    },
}
OID_TO_PURPOSE = {v["oid"]: k for k, v in PURPOSES.items()}


def validate(cert, required_purpose=None):
    """cert: {eku: [oid,...] | None, key_usage: [bit,...] | None}."""
    findings = []
    eku = cert.get("eku")
    key_usage = set(cert.get("key_usage") or [])

    if required_purpose is not None and required_purpose not in PURPOSES:
        return [f"unknown RFC 9509 purpose {required_purpose!r}"]

    if eku is None:
        # RFC 5280: absent EKU = valid for all purposes. This profile
        # only accepts explicit purpose binding.
        if required_purpose:
            findings.append(
                f"missing EKU extension; {required_purpose} must be explicit"
            )
        return findings

    if ANY_EKU in eku:
        findings.append("anyExtendedKeyUsage rejected by RFC 9509 profile")

    present = [OID_TO_PURPOSE[o] for o in eku if o in OID_TO_PURPOSE]
    if required_purpose and required_purpose not in present:
        findings.append(
            f"EKU does not contain {required_purpose} "
            f"({PURPOSES[required_purpose]['oid']})"
        )

    for purpose in present:
        allowed = PURPOSES[purpose]["key_usage_any_of"]
        if not key_usage:
            findings.append(f"{purpose}: keyUsage extension missing")
        elif not (key_usage & allowed):
            findings.append(
                f"{purpose}: keyUsage {sorted(key_usage)} lacks any of {sorted(allowed)}"
            )
    return findings


def self_check():
    good = {"eku": [PURPOSES["id-kp-jwt"]["oid"]], "key_usage": ["digitalSignature"]}
    assert validate(good, "id-kp-jwt") == []
    bad = {"eku": [ANY_EKU], "key_usage": ["digitalSignature"]}
    assert validate(bad, "id-kp-jwt")
    return True


if __name__ == "__main__":
    if "--self-check" in sys.argv:
        self_check()
        print("x509_eku_rfc9509 self-check ok")
