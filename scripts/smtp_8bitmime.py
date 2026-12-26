#!/usr/bin/env python3
"""SMTP 8BITMIME transport guardrails (RFC 6152, #29444).

BODY=7BIT|8BITMIME MAIL FROM handling and safe bounce-or-downgrade
when relaying to a peer that did not advertise 8BITMIME. Downgrade is
only ever a reversible content-transfer-encoding change; anything
that cannot be downgraded losslessly bounces -- it is never sent raw
to a 7-bit peer and never silently stripped.
"""

from __future__ import annotations

import sys

MAX_LINE = 998  # RFC 5321 line limit excluding CRLF
BODY_VALUES = ("7BIT", "8BITMIME")


def parse_ehlo_extensions(lines) -> set[str]:
    exts = set()
    for line in lines:
        text = line[4:].strip() if len(line) > 4 else ""
        if text:
            exts.add(text.split()[0].upper())
    return exts


def parse_body_param(mail_from: str) -> str | None:
    """Extract BODY= from a MAIL FROM line; None if absent."""
    for token in mail_from.replace(">", " ").split():
        if token.upper().startswith("BODY="):
            value = token[5:].upper()
            if value not in BODY_VALUES:
                raise ValueError(f"invalid BODY parameter: {value!r}")
            return value
    return None


def content_is_8bit(data: bytes) -> bool:
    return any(b > 127 for b in data)


def validate_message(data: bytes) -> list[str]:
    errors = []
    if b"\x00" in data:
        errors.append("NUL byte in message")
    for i, line in enumerate(data.split(b"\r\n")):
        if b"\r" in line or b"\n" in line:
            errors.append(f"bare CR/LF on line {i}")
        if len(line) > MAX_LINE:
            errors.append(f"line {i} exceeds {MAX_LINE} octets")
    return errors


def decide_relay(
    data: bytes,
    body_param: str | None,
    peer_extensions,
    content_type: str = "text/plain",
) -> str:
    """Return 'send-8bit', 'send-7bit', 'downgrade', or 'bounce'."""
    is8 = content_is_8bit(data)
    if body_param == "7BIT" and is8:
        return "bounce"  # sender promised 7-bit and broke it
    if not is8:
        return "send-7bit"
    if "8BITMIME" in {e.upper() for e in peer_extensions}:
        return "send-8bit"
    # Peer is 7-bit only: downgrade only where a CTE change is lossless.
    if content_type.lower().startswith("text/"):
        return "downgrade"
    return "bounce"


def downgrade_quoted_printable(data: bytes) -> bytes:
    """Lossless quoted-printable encoding of 8-bit content.

    Encodes every non-printable / 8-bit / '=' byte, keeps CRLF line
    structure, and soft-wraps so no output line exceeds 76 chars.
    """
    out_lines = []
    for raw in data.split(b"\r\n"):
        encoded = []
        for b in raw:
            if 33 <= b <= 126 and b != 61:  # printable except '='
                encoded.append(chr(b))
            elif b in (9, 32):
                encoded.append(chr(b))
            else:
                encoded.append(f"={b:02X}")
        line = "".join(encoded).rstrip(" \t")
        # Trailing whitespace must be encoded, not dropped.
        if len(line) < len("".join(encoded)):
            tail = "".join(encoded)[len(line) :]
            line += "".join(f"={ord(c):02X}" for c in tail)
        while len(line) > 75:
            out_lines.append(line[:75] + "=")
            line = line[75:]
        out_lines.append(line)
    return "\r\n".join(out_lines).encode("ascii")


def _self_check() -> None:
    assert parse_body_param("MAIL FROM:<a@b> BODY=8BITMIME") == "8BITMIME"
    assert decide_relay("héllo".encode(), "8BITMIME", {"8BITMIME"}) == "send-8bit"
    assert decide_relay("héllo".encode(), "8BITMIME", set()) == "downgrade"
    assert (
        decide_relay(b"\xff\x00", "8BITMIME", set(), "application/octet-stream")
        == "bounce"
    )
    assert downgrade_quoted_printable("héllo".encode()) == b"h=C3=A9llo"
    print("smtp_8bitmime: ok")


if __name__ == "__main__":
    _self_check()
    sys.exit(0)
