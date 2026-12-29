#!/usr/bin/env python3
"""Read-only NFC tag preview intake core (#21845, IDEA-0661).

Pure core: bounded NDEF message decoding, id:// URI normalization and
validation, duplicate-read suppression within one scan, distinct reader
outcomes (denied / canceled / unsupported / offline), and viewer-access
decisions that never auto-join, navigate externally, enroll, grant, or
write. A tag UID is never a credential and is ignored for authorization.

Host wiring (Android foreground dispatch, Chrome Web NFC, Core NFC) stays
on the umbrella; this module is the host-independent decision core.
"""

from __future__ import annotations

import re
from dataclasses import dataclass, field

MAX_NDEF_BYTES = 1024
MAX_URI_CHARS = 512

# NDEF URI record prefix table (subset; unknown codes are refused).
URI_PREFIXES = {
    0x00: "",
    0x01: "http://www.",
    0x02: "https://www.",
    0x03: "http://",
    0x04: "https://",
}

_ID_URI_RE = re.compile(r"^id://([a-z0-9][a-z0-9-]*)/([A-Za-z0-9._~-]+)$")


@dataclass(frozen=True)
class NdefRecord:
    tnf: int  # type name format; 1 = well-known
    type: bytes
    payload: bytes


def parse_ndef(message: bytes) -> dict:
    """Bounded NDEF parse: short records only, no truncation tolerated."""
    if len(message) > MAX_NDEF_BYTES:
        return {"result": "refused", "reason": "oversized NDEF message"}
    records: list[NdefRecord] = []
    offset = 0
    while offset < len(message):
        if offset + 3 > len(message):
            return {"result": "refused", "reason": "truncated record header"}
        header = message[offset]
        short = bool(header & 0x10)
        has_id = bool(header & 0x08)
        tnf = header & 0x07
        type_len = message[offset + 1]
        pos = offset + 2
        if short:
            if pos >= len(message):
                return {"result": "refused", "reason": "truncated payload length"}
            payload_len = message[pos]
            pos += 1
        else:
            if pos + 4 > len(message):
                return {"result": "refused", "reason": "truncated payload length"}
            payload_len = int.from_bytes(message[pos : pos + 4], "big")
            pos += 4
        id_len = 0
        if has_id:
            if pos >= len(message):
                return {"result": "refused", "reason": "truncated id length"}
            id_len = message[pos]
            pos += 1
        end = pos + type_len + id_len + payload_len
        if end > len(message):
            return {"result": "refused", "reason": "record overruns message"}
        rtype = message[pos : pos + type_len]
        payload = message[pos + type_len + id_len : end]
        records.append(NdefRecord(tnf=tnf, type=rtype, payload=payload))
        offset = end
        if header & 0x40:  # message-end flag
            break
    if offset != len(message):
        return {"result": "refused", "reason": "trailing bytes after message end"}
    return {"result": "parsed", "records": records}


def decode_uri_candidate(records: list[NdefRecord]) -> dict:
    """Exactly one well-known URI record, or a named refusal (no ambiguity)."""
    uri_records = [r for r in records if r.tnf == 1 and r.type == b"U"]
    if not uri_records:
        return {"result": "refused", "reason": "no URI record"}
    if len(uri_records) > 1:
        return {"result": "refused", "reason": "ambiguous: multiple URI records"}
    payload = uri_records[0].payload
    if not payload:
        return {"result": "refused", "reason": "empty URI payload"}
    prefix = URI_PREFIXES.get(payload[0])
    if prefix is None:
        return {"result": "refused", "reason": "unknown URI prefix code"}
    try:
        rest = payload[1:].decode("utf-8")
    except UnicodeDecodeError:
        return {"result": "refused", "reason": "URI payload is not UTF-8"}
    return {"result": "candidate", "uri": prefix + rest}


def normalize_id_uri(uri: str) -> dict:
    """Validate an id:// candidate; external origins are never navigated."""
    if len(uri) > MAX_URI_CHARS:
        return {"result": "refused", "reason": "URI too long"}
    if any(ord(ch) < 0x20 or ord(ch) == 0x7F for ch in uri):
        return {"result": "refused", "reason": "control characters in URI"}
    if "@" in uri:
        return {"result": "refused", "reason": "userinfo not allowed"}
    match = _ID_URI_RE.match(uri)
    if not match:
        return {"result": "refused", "reason": "not a well-formed id:// URI"}
    namespace, object_id = match.groups()
    return {
        "result": "ok",
        "namespace": namespace,
        "object_id": object_id,
        "uri": f"id://{namespace}/{object_id}",
    }


@dataclass
class ScanSession:
    """One foreground scan: duplicate reads show exactly one preview."""

    seen: set[str] = field(default_factory=set)
    interrupted: bool = False

    def interrupt(self) -> None:
        self.interrupted = True
        self.seen.clear()

    def present(self, uri: str) -> str:
        if self.interrupted:
            return "session-interrupted"
        if uri in self.seen:
            return "duplicate-suppressed"
        self.seen.add(uri)
        return "preview"


READER_OUTCOMES = ("ready", "permission-denied", "canceled", "unsupported", "offline")


def preview_decision(
    uri: str,
    reader: str,
    viewer_access: str,  # "permitted" | "unknown" | "revoked"
    cached: bool,
    tag_uid: str | None = None,
) -> dict:
    """Final read-only decision. `tag_uid` is accepted and deliberately unused
    for authorization: a tag UID is never a credential."""
    del tag_uid
    if reader not in READER_OUTCOMES:
        raise ValueError(f"unknown reader outcome: {reader}")
    if reader in ("permission-denied", "canceled", "unsupported"):
        return {"result": reader, "actions": []}
    normalized = normalize_id_uri(uri)
    if normalized["result"] != "ok":
        return {"result": "refused", "reason": normalized["reason"], "actions": []}
    if reader == "offline" and not cached:
        return {"result": "offline", "reason": "object not cached", "actions": []}
    if viewer_access != "permitted":
        # Unknown and revoked are indistinguishable to the ordinary viewer.
        return {"result": "not-available", "actions": []}
    return {
        "result": "preview",
        "uri": normalized["uri"],
        "read_only": True,
        # Preview only: no join, external navigation, enrollment, grant, write.
        "actions": ["show-preview"],
    }


def _self_check() -> None:
    # One short well-known URI record: header MB|ME|SR|TNF=1, type "U".
    payload = b"\x00id://notes/abc-123"
    message = bytes([0xD1, 0x01, len(payload)]) + b"U" + payload
    parsed = parse_ndef(message)
    assert parsed["result"] == "parsed", parsed
    candidate = decode_uri_candidate(parsed["records"])
    assert candidate == {"result": "candidate", "uri": "id://notes/abc-123"}
    decision = preview_decision(candidate["uri"], "ready", "permitted", cached=False)
    assert decision["result"] == "preview" and decision["actions"] == ["show-preview"]
    assert (
        preview_decision("https://example.com/x", "ready", "permitted", False)["result"]
        == "refused"
    )
    session = ScanSession()
    assert session.present(candidate["uri"]) == "preview"
    assert session.present(candidate["uri"]) == "duplicate-suppressed"
    print("nfc_preview_intake self-check ok")


if __name__ == "__main__":
    _self_check()
