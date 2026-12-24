"""Document-signing EKU policy, RFC 9336 (#27087).

A document signer must carry id-kp-documentSigning. The legacy
stand-ins id-kp-emailProtection and anyExtendedKeyUsage are rejected
(or, during a migration window, warned about) instead of silently
authorizing document signatures.
"""

import re

DOCUMENT_SIGNING = "1.3.6.1.5.5.7.3.36"
EMAIL_PROTECTION = "1.3.6.1.5.5.7.3.4"
CODE_SIGNING = "1.3.6.1.5.5.7.3.3"
TIME_STAMPING = "1.3.6.1.5.5.7.3.8"
OCSP_SIGNING = "1.3.6.1.5.5.7.3.9"
ANY_EKU = "2.5.29.37.0"

_OID = re.compile(r"^(0|[1-9]\d*)\.(0|[1-9]\d*)(\.(0|[1-9]\d*))+$")


def valid_oid(oid):
    if not _OID.match(oid):
        return False
    first, second = (int(p) for p in oid.split(".")[:2])
    return first <= 2 and (first == 2 or second <= 39)


def evaluate_document_signer(eku_oids, *, allow_legacy=False):
    """eku_oids: list of EKU OIDs, or None when the extension is absent.

    Absent EKU means unrestricted under RFC 5280, which this policy
    deliberately does not accept for document signing: the purpose
    must be stated. Returns {accepted, errors, warnings}.
    """
    errors, warnings = [], []
    if eku_oids is None:
        errors.append(
            "no EKU extension: unrestricted certificates are not "
            "document signers; require id-kp-documentSigning"
        )
        return {"accepted": False, "errors": errors, "warnings": warnings}
    for oid in eku_oids:
        if not valid_oid(oid):
            errors.append(f"malformed OID: {oid!r}")
    legacy = [o for o in eku_oids if o in (EMAIL_PROTECTION, ANY_EKU)]
    if DOCUMENT_SIGNING not in eku_oids:
        if legacy and allow_legacy:
            warnings.append(
                "legacy EKU accepted during migration; reissue with "
                "id-kp-documentSigning (1.3.6.1.5.5.7.3.36)"
            )
        else:
            errors.append(
                "missing id-kp-documentSigning (1.3.6.1.5.5.7.3.36); "
                "emailProtection/anyExtendedKeyUsage do not authorize "
                "document signing"
            )
    elif legacy:
        warnings.append(
            "documentSigning present but legacy emailProtection/"
            "anyExtendedKeyUsage also asserted; narrow the EKU set"
        )
    return {"accepted": not errors, "errors": errors, "warnings": warnings}
