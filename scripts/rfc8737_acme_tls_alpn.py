#!/usr/bin/env python3
"""RFC 8737 ACME tls-alpn-01 support check (#25872).

Pure-stdlib validation of the tls-alpn-01 challenge certificate and
handshake observations for port-443-only edge deployments: the
acme-tls/1 ALPN protocol must be negotiated (and be the only one
offered by the validator), the certificate must carry a *critical*
id-pe-acmeIdentifier extension (OID 1.3.6.1.5.5.7.1.31) whose value is
the DER encoding of an OCTET STRING wrapping SHA-256(keyAuthorization),
the SAN must name the identifier being validated, and the server must
close immediately after the handshake without application data.
"""

from __future__ import annotations

import hashlib

ALPN_PROTOCOL = "acme-tls/1"
ACME_IDENTIFIER_OID = "1.3.6.1.5.5.7.1.31"  # { id-pe 31 }


def der_octet_string(payload: bytes) -> bytes:
    """DER encode an OCTET STRING (tag 0x04, definite length)."""
    length = len(payload)
    if length < 0x80:
        header = bytes([0x04, length])
    else:
        raw = length.to_bytes((length.bit_length() + 7) // 8, "big")
        header = bytes([0x04, 0x80 | len(raw)]) + raw
    return header + payload


def parse_der_octet_string(data: bytes) -> bytes:
    """Parse exactly one DER OCTET STRING; reject trailing bytes and
    indefinite/non-minimal lengths."""
    if len(data) < 2 or data[0] != 0x04:
        raise ValueError("not an OCTET STRING")
    first = data[1]
    if first < 0x80:
        length, offset = first, 2
    elif first == 0x80:
        raise ValueError("indefinite length not DER")
    else:
        count = first & 0x7F
        if count == 0 or len(data) < 2 + count:
            raise ValueError("truncated length")
        if data[2] == 0:
            raise ValueError("non-minimal length")
        length = int.from_bytes(data[2 : 2 + count], "big")
        if length < 0x80:
            raise ValueError("long form for short length")
        offset = 2 + count
    payload = data[offset : offset + length]
    if len(payload) != length:
        raise ValueError("truncated payload")
    if offset + length != len(data):
        raise ValueError("trailing bytes")
    return payload


def expected_extension_value(key_authorization: str) -> bytes:
    digest = hashlib.sha256(key_authorization.encode("utf-8")).digest()
    return der_octet_string(digest)


def validate_challenge_cert(
    cert: dict, *, identifier: str, key_authorization: str, now: int
) -> list[str]:
    """Return a list of failure codes; empty means the cert conforms.

    cert keys: san_dns (list), extensions (list of {oid, critical,
    value: bytes}), not_before, not_after (epoch seconds). A
    self-signed cert is explicitly acceptable (RFC 8737 section 3), so
    issuer/chain are not checked.
    """
    failures = []
    if identifier.lower() not in [s.lower() for s in cert.get("san_dns", [])]:
        failures.append("san_missing_identifier")
    acme_exts = [
        e for e in cert.get("extensions", []) if e.get("oid") == ACME_IDENTIFIER_OID
    ]
    if len(acme_exts) != 1:
        failures.append("acme_extension_count")
    else:
        ext = acme_exts[0]
        if not ext.get("critical"):
            failures.append("acme_extension_not_critical")
        try:
            payload = parse_der_octet_string(ext.get("value", b""))
        except ValueError:
            failures.append("acme_extension_not_der_octet_string")
        else:
            if len(payload) != 32:
                failures.append("acme_extension_digest_length")
            elif ext["value"] != expected_extension_value(key_authorization):
                failures.append("acme_extension_digest_mismatch")
    if not (cert.get("not_before", 0) <= now <= cert.get("not_after", 0)):
        failures.append("cert_not_currently_valid")
    return failures


def check_support(observation: dict) -> dict:
    """Judge a probe of a TLS-terminating endpoint for tls-alpn-01.

    observation keys: offered_alpn, negotiated_alpn, cert (as above or
    None), identifier, key_authorization, now, app_data_bytes,
    closed_after_handshake.
    """
    failures = []
    if observation.get("offered_alpn") != [ALPN_PROTOCOL]:
        failures.append("validator_must_offer_only_acme_tls_1")
    if observation.get("negotiated_alpn") != ALPN_PROTOCOL:
        failures.append("acme_tls_1_not_negotiated")
    cert = observation.get("cert")
    if cert is None:
        failures.append("no_certificate")
    else:
        failures.extend(
            validate_challenge_cert(
                cert,
                identifier=observation["identifier"],
                key_authorization=observation["key_authorization"],
                now=observation["now"],
            )
        )
    if observation.get("app_data_bytes", 0):
        failures.append("application_data_sent")
    if not observation.get("closed_after_handshake"):
        failures.append("not_closed_after_handshake")
    return {"supported": not failures, "failures": failures}
