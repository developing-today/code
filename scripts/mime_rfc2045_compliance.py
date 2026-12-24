#!/usr/bin/env python3
"""MIME parser compliance (RFC 2045) (#27363).

Verifies the rules a parser must not get wrong: Content-Type type,
subtype, and parameter names are case-insensitive; the subtype is
mandatory; Quoted-Printable soft line breaks are stripped (and hard
breaks preserved); and a Content-Transfer-Encoding that the
transport domain cannot carry must be re-encoded, while encodings
the domain can carry pass through unchanged.
"""
import re
import sys

_TOKEN = re.compile(r"^[!#$%&'*+\-.^_`|~0-9A-Za-z]+$")
_KNOWN_ENCODINGS = {"7bit", "8bit", "binary", "quoted-printable", "base64"}
# What each transport domain can carry without re-encoding.
_DOMAIN_CARRIES = {
    "7bit": {"7bit", "quoted-printable", "base64"},
    "8bit": {"7bit", "8bit", "quoted-printable", "base64"},
    "binary": {"7bit", "8bit", "binary", "quoted-printable", "base64"},
}


def parse_content_type(value):
    """Return (type, subtype, params) with names lower-cased."""
    if not isinstance(value, str) or not value.strip():
        raise ValueError("Content-Type must be a non-empty string")
    parts = value.split(";")
    main = parts[0].strip().lower()
    if "/" not in main:
        raise ValueError(
            f"Content-Type {value!r} has no subtype; subtype is mandatory")
    maintype, subtype = (piece.strip() for piece in main.split("/", 1))
    if not maintype or not subtype:
        raise ValueError(
            f"Content-Type {value!r} needs both type and subtype")
    for piece in (maintype, subtype):
        if not _TOKEN.match(piece):
            raise ValueError(f"invalid Content-Type token: {piece!r}")
    params = {}
    for part in parts[1:]:
        part = part.strip()
        if not part:
            continue
        if "=" not in part:
            raise ValueError(f"Content-Type parameter lacks '=': {part!r}")
        name, param_value = part.split("=", 1)
        name = name.strip().lower()
        if not _TOKEN.match(name):
            raise ValueError(f"invalid parameter name: {name!r}")
        param_value = param_value.strip()
        if len(param_value) >= 2 and param_value[0] == '"' \
                and param_value[-1] == '"':
            param_value = param_value[1:-1].replace('\\"', '"') \
                                         .replace("\\\\", "\\")
        params[name] = param_value
    return maintype, subtype, params


def decode_quoted_printable(data):
    """Decode QP bytes: strip soft breaks, keep hard breaks."""
    if isinstance(data, str):
        data = data.encode("ascii")
    out = bytearray()
    i = 0
    while i < len(data):
        byte = data[i]
        if byte == 0x3D:  # '='
            rest = data[i + 1:i + 3]
            if rest == b"\r\n":
                i += 3  # soft line break: stripped entirely
                continue
            if data[i + 1:i + 2] == b"\n":
                i += 2
                continue
            if len(rest) == 2 and all(
                    chr(c) in "0123456789ABCDEFabcdef" for c in rest):
                out.append(int(rest, 16))
                i += 3
                continue
            raise ValueError(f"invalid Quoted-Printable escape at {i}")
        out.append(byte)
        i += 1
    return bytes(out)


def check_transfer_encoding(value, transport_domain="7bit"):
    """Return (normalised encoding, errors) for a transport domain."""
    encoding = str(value or "7bit").strip().lower()
    domain = str(transport_domain).strip().lower()
    errors = []
    if domain not in _DOMAIN_CARRIES:
        errors.append(f"unknown transport domain: {transport_domain!r}")
        return encoding, errors
    if encoding not in _KNOWN_ENCODINGS and not encoding.startswith("x-"):
        errors.append(f"unknown Content-Transfer-Encoding: {value!r}")
    elif encoding in _KNOWN_ENCODINGS \
            and encoding not in _DOMAIN_CARRIES[domain]:
        errors.append(
            f"{encoding} cannot pass through a {domain} transport "
            "domain; re-encode as quoted-printable or base64")
    # x- encodings and domain-compatible encodings pass through.
    return encoding, errors


def compliance_check(headers, transport_domain="7bit"):
    """Return RFC 2045 violations for a header mapping."""
    errors = []
    lowered = {str(k).lower(): v for k, v in (headers or {}).items()}
    if "content-type" in lowered:
        try:
            parse_content_type(lowered["content-type"])
        except ValueError as exc:
            errors.append(str(exc))
    if "mime-version" in lowered:
        version = str(lowered["mime-version"]).strip()
        if not version.startswith("1."):
            errors.append(f"MIME-Version must be 1.x, got {version!r}")
    _, encoding_errors = check_transfer_encoding(
        lowered.get("content-transfer-encoding", "7bit"), transport_domain)
    errors += encoding_errors
    return errors


def main():
    assert parse_content_type('Text/Plain; Charset="UTF-8"') == \
        ("text", "plain", {"charset": "UTF-8"})
    assert decode_quoted_printable(b"soft=\r\nbreak hard\r\nline") == \
        b"softbreak hard\r\nline"
    assert compliance_check({"Content-Type": "text/plain"}) == []
    print("mime_rfc2045_compliance: ok")
    return 0


if __name__ == "__main__":
    sys.exit(main())
