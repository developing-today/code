#!/usr/bin/env python3
"""COSE protected 'typ' header validation (RFC 9596, issue #27062).

A verifier must require header label 16 (typ) in the *protected* header
bucket and match it against an expected media-type or CoAP Content-Format
allowlist, so a token minted for one protocol cannot be replayed into
another. A typ found only in the unprotected bucket is not integrity
protected and must never satisfy the check.
"""

import re
import sys

TYP_LABEL = 16
_TOKEN = r"[!#$%&'*+\-.^_`|~0-9A-Za-z]+"
_MEDIA_TYPE = re.compile(rf"^{_TOKEN}/{_TOKEN}(;{_TOKEN}={_TOKEN})*$")


def normalize_media_type(value):
    """Lowercase type/subtype and parameter names; strip whitespace."""
    parts = [p.strip() for p in value.split(";")]
    head = parts[0].lower()
    params = []
    for p in parts[1:]:
        if "=" in p:
            k, v = p.split("=", 1)
            params.append(f"{k.strip().lower()}={v.strip()}")
        else:
            params.append(p.lower())
    return ";".join([head] + params)


def validate_typ(
    protected, unprotected, expected_media_types=(), expected_content_formats=()
):
    """Return a list of findings; empty means the typ check passes."""
    findings = []
    protected = protected or {}
    unprotected = unprotected or {}
    if TYP_LABEL in unprotected:
        findings.append(
            "typ (label 16) present in unprotected header: not integrity "
            "protected, must not be trusted (RFC 9596)"
        )
    if TYP_LABEL not in protected:
        findings.append(
            "typ (label 16) missing from protected header: required to "
            "prevent cross-protocol replay (RFC 9596)"
        )
        return findings
    value = protected[TYP_LABEL]
    if isinstance(value, bool):
        findings.append(
            "typ must be a media-type string or CoAP "
            "Content-Format integer, not a boolean"
        )
    elif isinstance(value, int):
        if value < 0:
            findings.append("CoAP Content-Format typ must be non-negative")
        elif not expected_content_formats:
            findings.append(
                "no expected Content-Format allowlist configured: "
                "typ cannot be matched, refusing"
            )
        elif value not in expected_content_formats:
            findings.append(
                f"typ Content-Format {value} not in expected allowlist "
                f"{sorted(expected_content_formats)}"
            )
    elif isinstance(value, str):
        if not _MEDIA_TYPE.match(value.strip()):
            findings.append(f"typ {value!r} is not a well-formed media type")
        elif not expected_media_types:
            findings.append(
                "no expected media-type allowlist configured: "
                "typ cannot be matched, refusing"
            )
        elif normalize_media_type(value) not in {
            normalize_media_type(m) for m in expected_media_types
        }:
            findings.append(
                f"typ {value!r} not in expected media-type allowlist "
                f"{sorted(expected_media_types)}"
            )
    else:
        findings.append(f"typ must be str or int, got {type(value).__name__}")
    return findings


def self_check():
    assert validate_typ({16: "application/cwt"}, {}, ["application/cwt"]) == []
    assert validate_typ({}, {16: "application/cwt"}, ["application/cwt"])
    assert validate_typ({16: 60}, {}, [], [60]) == []
    return True


if __name__ == "__main__":
    if "--self-check" in sys.argv:
        self_check()
        print("cose_typ_rfc9596 self-check ok")
