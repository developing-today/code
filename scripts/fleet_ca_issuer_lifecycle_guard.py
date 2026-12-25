#!/usr/bin/env python3
"""Fleet CA issuer & leaf lifecycle guard (#9164).

Design/synthetic only under #9155 safety gates: no production CA,
vault writes, or rotations. Issuer sets carry independent A/B
per-algorithm partitions; renew (same key) stays distinct from
rotate (new key); AIA caIssuers are issuer-correct with explicit
valid chains distributed; CDPs point only at signer-issued CRLs
that already exist; OCSP URLs appear only for a functional
supported service; cross-signing never confers algorithm support;
private Web naming is not public WebPKI trust.
"""


def evaluate(snap):
    f = []
    if (
        snap.get("production_ca")
        or snap.get("vault_writes")
        or snap.get("production_rotations")
    ):
        f.append("production-action-under-design-gate")
    if not snap.get("independent_ab_partitions"):
        f.append("issuer-partitions-not-independent")
    if snap.get("renew_rotate_conflated"):
        f.append("renew-rotate-conflated")
    if not snap.get("aia_issuer_correct"):
        f.append("aia-not-issuer-correct")
    if not snap.get("explicit_chains_distributed"):
        f.append("explicit-chains-not-distributed")
    if snap.get("cdp_embedded") and not snap.get("signed_crl_exists"):
        f.append("cdp-before-signed-crl-exists")
    if snap.get("ocsp_url_embedded") and not snap.get("ocsp_service_functional"):
        f.append("ocsp-url-without-functional-service")
    if snap.get("cross_sign_claims_algorithm_support"):
        f.append("cross-sign-claims-algorithm-support")
    if snap.get("private_naming_claims_public_trust"):
        f.append("private-naming-claims-public-trust")
    if not snap.get("publication_manifest_schema"):
        f.append("no-publication-manifest-schema")
    return f


def _self_check():
    ok = {
        "production_ca": False,
        "vault_writes": False,
        "production_rotations": False,
        "independent_ab_partitions": True,
        "renew_rotate_conflated": False,
        "aia_issuer_correct": True,
        "explicit_chains_distributed": True,
        "cdp_embedded": True,
        "signed_crl_exists": True,
        "ocsp_url_embedded": False,
        "ocsp_service_functional": False,
        "cross_sign_claims_algorithm_support": False,
        "private_naming_claims_public_trust": False,
        "publication_manifest_schema": True,
    }
    assert evaluate(ok) == []
    assert "cdp-before-signed-crl-exists" in evaluate(dict(ok, signed_crl_exists=False))
    print("fleet_ca_issuer_lifecycle_guard self-check OK")


if __name__ == "__main__":
    _self_check()
