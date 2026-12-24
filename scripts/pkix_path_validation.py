#!/usr/bin/env python3
"""PKIX path-validation checks (RFC 5280) (#27329).

Models the three validator behaviours that are easiest to get
subtly wrong, over plain certificate mappings
(``subject``, ``issuer``, ``basic_constraints`` {ca, path_len},
``key_usage`` set or None, ``extensions`` [{oid, critical}]):

* Unknown *critical* extensions must be rejected (RFC 5280
  s4.2); unknown non-critical extensions are ignored, and a
  recognised critical extension is fine.
* Basic Constraints ``pathLenConstraint`` (s4.2.1.9) bounds the
  number of non-self-issued CA certificates that may follow the
  CA certificate in the path: path_len 0 on an intermediate
  means it may issue end-entity certificates only.
* Key Usage (s4.2.1.3): an issuer whose keyUsage is present
  must assert keyCertSign, and a CRL issuer must assert
  cRLSign.  An absent keyUsage extension is unrestricted --
  reported as a warning, not silently treated as asserted.
"""

RECOGNISED_OIDS = {
    "2.5.29.14",  # subjectKeyIdentifier
    "2.5.29.15",  # keyUsage
    "2.5.29.17",  # subjectAltName
    "2.5.29.19",  # basicConstraints
    "2.5.29.31",  # cRLDistributionPoints
    "2.5.29.32",  # certificatePolicies
    "2.5.29.35",  # authorityKeyIdentifier
    "2.5.29.37",  # extKeyUsage
}


def _extensions(cert):
    return list(cert.get("extensions") or [])


def validate_crl_signer(cert):
    """(errors, warnings) for using this cert to sign CRLs."""
    errors, warnings = [], []
    usage = cert.get("key_usage")
    if usage is None:
        warnings.append(
            f"{cert.get('subject')}: keyUsage absent (unrestricted); "
            "cRLSign is not explicitly asserted"
        )
    elif "cRLSign" not in usage:
        errors.append(
            f"{cert.get('subject')}: keyUsage {sorted(usage)} does not "
            "assert cRLSign; must not sign CRLs"
        )
    basic = cert.get("basic_constraints") or {}
    if not basic.get("ca"):
        errors.append(f"{cert.get('subject')}: CRL issuer is not a CA")
    return errors, warnings


def validate_path(chain, recognised_oids=RECOGNISED_OIDS):
    """Validate a leaf-first chain [leaf, intermediate..., root]."""
    errors, warnings = [], []
    if not chain:
        return ["empty certificate path"], warnings
    for index, cert in enumerate(chain):
        subject = cert.get("subject")
        for ext in _extensions(cert):
            oid = str(ext.get("oid"))
            if ext.get("critical") and oid not in recognised_oids:
                errors.append(
                    f"{subject}: unknown critical extension {oid} "
                    "must be rejected"
                )
        basic = cert.get("basic_constraints")
        if basic is not None:
            if basic.get("path_len") is not None and not basic.get("ca"):
                errors.append(
                    f"{subject}: pathLenConstraint present but cA is false"
                )
            if (basic.get("path_len") or 0) < 0:
                errors.append(f"{subject}: negative pathLenConstraint")
        if index + 1 < len(chain):
            issuer = chain[index + 1]
            if cert.get("issuer") != issuer.get("subject"):
                errors.append(
                    f"{subject}: issuer {cert.get('issuer')!r} does not "
                    f"match next certificate {issuer.get('subject')!r}"
                )
    # Issuer-side checks for every CA certificate in the path.
    for index in range(1, len(chain)):
        cert = chain[index]
        subject = cert.get("subject")
        basic = cert.get("basic_constraints") or {}
        if not basic.get("ca"):
            errors.append(f"{subject}: issuer certificate is not a CA")
            continue
        usage = cert.get("key_usage")
        if usage is None:
            warnings.append(
                f"{subject}: keyUsage absent (unrestricted); "
                "keyCertSign is not explicitly asserted"
            )
        elif "keyCertSign" not in usage:
            errors.append(
                f"{subject}: keyUsage {sorted(usage)} does not assert "
                "keyCertSign; must not issue certificates"
            )
        path_len = basic.get("path_len")
        if path_len is not None:
            following_ca = sum(
                1 for below in chain[1:index]
                if (below.get("basic_constraints") or {}).get("ca")
                and below.get("subject") != below.get("issuer")
            )
            if following_ca > path_len:
                errors.append(
                    f"{subject}: pathLenConstraint {path_len} exceeded by "
                    f"{following_ca} CA certificate(s) below it"
                )
    root = chain[-1]
    if root.get("subject") != root.get("issuer"):
        warnings.append(
            f"{root.get('subject')}: path does not end in a self-issued "
            "trust anchor"
        )
    return errors, warnings
