"""RFC 8428 SenML base-field resolution checks (issue #27148).

Single-pass left-to-right propagation of the bn/bt/bu/bv/bs base fields,
unpadded base64url vd values in JSON/XML form, and the 1-to-1 mapping
between JSON string labels and CBOR integer labels (-6..8, RFC 8428
Table 1 / section 6). Refs #21513, #18437, #20785.
Library module; no command line (operator-script contract #3352).
"""

from __future__ import annotations

import base64
import binascii
import re

# RFC 8428 section 6: JSON label -> CBOR integer label.
CBOR_LABELS = {
    "bver": -1,
    "bn": -2,
    "bt": -3,
    "bu": -4,
    "bv": -5,
    "bs": -6,
    "n": 0,
    "u": 1,
    "v": 2,
    "vs": 3,
    "vb": 4,
    "s": 5,
    "t": 6,
    "ut": 7,
    "vd": 8,
}
JSON_LABELS = {value: key for key, value in CBOR_LABELS.items()}
_BASE_FIELDS = ("bn", "bt", "bu", "bv", "bs")
_VALUE_FIELDS = ("v", "vs", "vb", "vd")
_B64URL = re.compile(r"^[A-Za-z0-9_-]*$")


def to_cbor_labels(record: dict) -> dict:
    """Map a JSON-label record to CBOR integer labels; reject unknowns."""
    out = {}
    for key, value in record.items():
        if key not in CBOR_LABELS:
            raise ValueError(f"unknown SenML label {key!r}")
        out[CBOR_LABELS[key]] = value
    return out


def from_cbor_labels(record: dict) -> dict:
    """Map a CBOR-integer-label record back to JSON labels."""
    out = {}
    for key, value in record.items():
        if key not in JSON_LABELS:
            raise ValueError(f"unknown SenML CBOR label {key!r}")
        out[JSON_LABELS[key]] = value
    return out


def decode_vd(text: str) -> bytes:
    """Decode a vd value: base64url WITHOUT padding (RFC 8428 section 5).

    Padded input, standard-alphabet '+'/'/' characters, and impossible
    lengths (mod 4 == 1) are rejected, not repaired.
    """
    if "=" in text:
        raise ValueError("vd must be unpadded base64url; '=' padding found")
    if not _B64URL.match(text):
        raise ValueError("vd contains characters outside the base64url alphabet")
    if len(text) % 4 == 1:
        raise ValueError("vd length mod 4 == 1 cannot be valid base64url")
    try:
        return base64.urlsafe_b64decode(text + "=" * (-len(text) % 4))
    except binascii.Error as exc:
        raise ValueError(f"invalid vd base64url: {exc}") from exc


def resolve(records: list[dict]) -> list[dict]:
    """Resolve base fields in one left-to-right pass.

    Base fields in a record apply to that record and carry forward until
    replaced; they never apply backwards. Resolved records carry name
    (bn+n), time (bt+t, t defaulting to 0), unit (u else bu), value
    (bv+v, either alone), and sum (bs+s, either alone).
    """
    base: dict = {}
    resolved = []
    for record in records:
        unknown = set(record) - set(CBOR_LABELS)
        if unknown:
            raise ValueError(f"unknown SenML labels {sorted(unknown)}")
        values = [f for f in _VALUE_FIELDS if f in record]
        if len(values) > 1:
            raise ValueError(f"record has multiple value fields {values}")
        for field in _BASE_FIELDS:
            if field in record:
                base[field] = record[field]
        out: dict = {}
        name = str(base.get("bn", "")) + str(record.get("n", ""))
        if name:
            out["n"] = name
        out["t"] = base.get("bt", 0) + record.get("t", 0)
        unit = record.get("u", base.get("bu"))
        if unit is not None:
            out["u"] = unit
        if "v" in record or "bv" in base:
            out["v"] = base.get("bv", 0) + record.get("v", 0)
        for field in ("vs", "vb"):
            if field in record:
                out[field] = record[field]
        if "vd" in record:
            out["vd"] = decode_vd(record["vd"])
        if "s" in record or "bs" in base:
            out["s"] = base.get("bs", 0) + record.get("s", 0)
        if "ut" in record:
            out["ut"] = record["ut"]
        resolved.append(out)
    return resolved
