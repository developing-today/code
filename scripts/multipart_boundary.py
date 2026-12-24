#!/usr/bin/env python3
"""Multipart boundary / CRLF parser (RFC 2046, issue #27405).

Edge cases pinned here:

* the CRLF immediately preceding ``--<boundary>`` belongs to the
  delimiter, not to the part body, and is stripped;
* a nested multipart must use a boundary distinct from its parent
  (and from every ancestor), or inner delimiters would be mistaken
  for outer ones;
* a missing closing ``--<boundary>--`` terminator is rejected
  instead of silently returning a truncated final part;
* boundary-like bytes inside a body (``--boundary`` not preceded by
  CRLF, or followed by non-delimiter characters) are content, not
  delimiters; transport padding after a delimiter is tolerated.

Pure core over bytes; nothing is read from the network or disk.
"""

from __future__ import annotations

from dataclasses import dataclass, field

_BCHARS = set(
    "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789'()+_,-./:=? "
)


def validate_boundary(boundary: str) -> list[str]:
    """RFC 2046 boundary grammar: 1-70 bchars, no trailing space."""
    findings: list[str] = []
    if not boundary:
        findings.append("boundary is empty")
    if len(boundary) > 70:
        findings.append(f"boundary is {len(boundary)} chars, over the 70-char cap")
    bad = [c for c in boundary if c not in _BCHARS]
    if bad:
        findings.append(f"boundary contains non-bchars characters: {bad!r}")
    if boundary.endswith(" "):
        findings.append("boundary must not end with a space")
    return findings


@dataclass
class Part:
    headers: dict[str, str]
    body: bytes
    children: list["Part"] = field(default_factory=list)

    @property
    def content_type(self) -> str:
        return (
            self.headers.get("content-type", "text/plain").split(";")[0].strip().lower()
        )


def _delimiter_kind(body: bytes, pos: int, boundary: bytes) -> str | None:
    """Classify bytes at ``pos`` (just after ``--<boundary>``).

    Returns "close", "open", or None when this is not a delimiter
    line at all (boundary-like content).
    """
    rest = body[pos:]
    if rest.startswith(b"--"):
        tail = rest[2:]
        # Closing delimiter: optional transport padding, then CRLF/EOF.
        stripped = tail.lstrip(b" \t")
        if stripped == b"" or stripped.startswith(b"\r\n"):
            return "close"
        return None
    stripped = rest.lstrip(b" \t")
    if stripped.startswith(b"\r\n"):
        return "open"
    return None


def _split_headers(raw: bytes) -> tuple[dict[str, str], bytes]:
    if raw.startswith(b"\r\n"):
        return {}, raw[2:]
    head, sep, body = raw.partition(b"\r\n\r\n")
    if not sep:
        # No header/body separator: treat the whole part as body with
        # no headers only if it contains no header-like line; RFC 2046
        # parts carry a header block, so reject ambiguity.
        raise ValueError("multipart part has no header/body separator (CRLF CRLF)")
    headers: dict[str, str] = {}
    current: str | None = None
    for line in head.split(b"\r\n"):
        text = line.decode("utf-8", "replace")
        if text[:1] in (" ", "\t") and current is not None:
            headers[current] += " " + text.strip()
            continue
        name, colon, value = text.partition(":")
        if not colon:
            raise ValueError(f"malformed part header line: {text!r}")
        current = name.strip().lower()
        headers[current] = value.strip()
    return headers, body


def parse_multipart(
    body: bytes, boundary: str, _ancestors: tuple[str, ...] = ()
) -> list[Part]:
    """Parse a multipart body; raises ValueError on any violation."""
    problems = validate_boundary(boundary)
    if problems:
        raise ValueError("; ".join(problems))
    if boundary in _ancestors:
        raise ValueError(
            f"nested multipart reuses ancestor boundary {boundary!r}; "
            "nested multiparts must use distinct boundaries"
        )
    marker = b"--" + boundary.encode("ascii")

    # Locate the first delimiter: at offset 0, or after a CRLF
    # (anything before it is the preamble and is ignored).
    pos: int | None = None
    if (
        body.startswith(marker)
        and _delimiter_kind(body, len(marker), marker) is not None
    ):
        pos = 0
    else:
        search = 0
        while True:
            found = body.find(b"\r\n" + marker, search)
            if found == -1:
                break
            after = found + 2 + len(marker)
            if _delimiter_kind(body, after, marker) is not None:
                pos = found + 2
                break
            search = found + 2
    if pos is None:
        raise ValueError(f"no opening delimiter --{boundary} found")

    parts: list[Part] = []
    while True:
        after = pos + len(marker)
        kind = _delimiter_kind(body, after, marker)
        if kind == "close":
            return parts
        if kind != "open":
            raise ValueError(f"malformed delimiter at offset {pos}")
        # Skip transport padding and the delimiter's CRLF.
        cursor = after
        while body[cursor : cursor + 1] in (b" ", b"\t"):
            cursor += 1
        cursor += 2  # CRLF
        content_start = cursor

        # Find the next real delimiter. Its preceding CRLF is part of
        # the delimiter, so the part body ends before that CRLF.
        search = content_start
        while True:
            found = body.find(b"\r\n" + marker, search)
            if found == -1:
                raise ValueError(
                    f"missing closing terminator --{boundary}-- "
                    "(truncated multipart body)"
                )
            after_next = found + 2 + len(marker)
            if _delimiter_kind(body, after_next, marker) is not None:
                raw_part = body[content_start:found]
                pos = found + 2
                break
            search = found + 2

        headers, part_body = _split_headers(raw_part)
        part = Part(headers=headers, body=part_body)
        if part.content_type.startswith("multipart/"):
            child_boundary = _boundary_parameter(headers.get("content-type", ""))
            if child_boundary is None:
                raise ValueError("nested multipart part has no boundary parameter")
            part.children = parse_multipart(
                part_body, child_boundary, _ancestors + (boundary,)
            )
        parts.append(part)


def _boundary_parameter(content_type: str) -> str | None:
    for piece in content_type.split(";")[1:]:
        name, eq, value = piece.partition("=")
        if eq and name.strip().lower() == "boundary":
            return value.strip().strip('"')
    return None


def main() -> int:
    body = (
        b"--BB\r\nContent-Type: text/plain\r\n\r\nhello\r\n"
        b"--BB\r\nContent-Type: text/plain\r\n\r\nworld\r\n--BB--\r\n"
    )
    parts = parse_multipart(body, "BB")
    assert [p.body for p in parts] == [b"hello", b"world"]
    print("multipart-boundary: ok")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
