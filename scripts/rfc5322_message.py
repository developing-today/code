"""RFC 5322 Internet Message Format: parser/emitter conformance helper.

Covers the checks named in developing-today/code#27330:

- bare CR / bare LF rejection anywhere in the message (section 2.3: CR
  and LF MUST only occur together as CRLF),
- the 998-octet physical line ceiling (section 2.1.1; lines over the
  78-octet SHOULD are reported as warnings, not errors),
- CRLF + WSP unfolding of header fields (section 2.2.3: unfolding is
  removal of the CRLF immediately followed by WSP),
- From:/Sender: cardinality (section 3.6.2: exactly one From field;
  Sender is required when From carries more than one mailbox, appears
  at most once, and carries exactly one mailbox).

Stdlib only.  ``validate_message`` parses and checks; ``emit_message``
renders headers/body back to wire bytes, folding long lines at WSP so
no physical line exceeds 78 octets where a fold point exists, and
refusing anything it cannot emit within the 998 ceiling.
"""

from __future__ import annotations

MAX_LINE = 998  # RFC 5322 section 2.1.1 MUST NOT exceed
RECOMMENDED_LINE = 78  # RFC 5322 section 2.1.1 SHOULD NOT exceed


class MessageError(ValueError):
    """Raised when a message violates an RFC 5322 MUST-level rule."""


def _check_crlf(data: bytes) -> None:
    i = 0
    while i < len(data):
        byte = data[i]
        if byte == 0x0D:  # CR
            if i + 1 >= len(data) or data[i + 1] != 0x0A:
                raise MessageError(f"bare CR at offset {i}")
            i += 2
            continue
        if byte == 0x0A:  # LF not consumed as part of CRLF above
            raise MessageError(f"bare LF at offset {i}")
        i += 1


def count_mailboxes(value: str) -> int:
    """Count mailboxes in an address-list field value.

    Splits on top-level commas only: commas inside quoted strings,
    angle-addr brackets, and (comments) do not separate mailboxes.
    Empty list elements (leading/trailing/doubled commas) are errors,
    matching the RFC 5322 mailbox-list grammar.
    """
    parts: list[str] = []
    depth_angle = 0
    depth_paren = 0
    in_quote = False
    escaped = False
    current: list[str] = []
    for ch in value:
        if escaped:
            current.append(ch)
            escaped = False
            continue
        if ch == "\\" and (in_quote or depth_paren):
            current.append(ch)
            escaped = True
            continue
        if ch == '"' and not depth_paren:
            in_quote = not in_quote
            current.append(ch)
            continue
        if not in_quote:
            if ch == "<":
                depth_angle += 1
            elif ch == ">":
                depth_angle = max(0, depth_angle - 1)
            elif ch == "(":
                depth_paren += 1
            elif ch == ")":
                depth_paren = max(0, depth_paren - 1)
            elif ch == "," and depth_angle == 0 and depth_paren == 0:
                parts.append("".join(current))
                current = []
                continue
        current.append(ch)
    if in_quote:
        raise MessageError("unterminated quoted string in address list")
    parts.append("".join(current))
    mailboxes = [p.strip() for p in parts]
    if any(not m for m in mailboxes):
        raise MessageError("empty mailbox in address list")
    return len(mailboxes)


def validate_message(data: bytes) -> dict:
    """Parse and check a wire-format message.

    Returns {"headers": [(name, unfolded_value), ...], "body": bytes,
    "warnings": [str, ...]}.  Raises MessageError on any MUST-level
    violation named in the module docstring.
    """
    _check_crlf(data)
    warnings: list[str] = []
    lines = data.split(b"\r\n")
    # A trailing CRLF yields a final empty element; that is the last
    # line terminator, not an extra blank line.
    for index, line in enumerate(lines):
        if len(line) > MAX_LINE:
            raise MessageError(
                f"line {index + 1} is {len(line)} octets, over the "
                f"{MAX_LINE}-octet ceiling (RFC 5322 section 2.1.1)"
            )
        if len(line) > RECOMMENDED_LINE:
            warnings.append(
                f"line {index + 1} is {len(line)} octets, over the "
                f"recommended {RECOMMENDED_LINE}"
            )
    if b"\r\n\r\n" in data:
        head, body = data.split(b"\r\n\r\n", 1)
    elif data.endswith(b"\r\n"):
        head, body = data[:-2], b""
    else:
        raise MessageError("message has no header/body separator")
    headers: list[tuple[str, str]] = []
    for raw in head.split(b"\r\n"):
        if raw[:1] in (b" ", b"\t"):
            if not headers:
                raise MessageError("continuation line before any header field")
            name, value = headers[-1]
            # Unfolding: the CRLF is removed, the WSP remains.
            headers[-1] = (name, value + raw.decode("ascii", "strict"))
            continue
        if b":" not in raw:
            raise MessageError(f"header line without colon: {raw!r}")
        name_b, value_b = raw.split(b":", 1)
        if not name_b or any(b < 33 or b > 126 or b == 58 for b in name_b):
            raise MessageError(f"invalid header field name: {name_b!r}")
        try:
            value = value_b.decode("ascii")
        except UnicodeDecodeError as exc:
            raise MessageError("non-ASCII octet in header value") from exc
        headers.append((name_b.decode("ascii"), value))
    _check_from_sender(headers)
    return {"headers": headers, "body": body, "warnings": warnings}


def _check_from_sender(headers: list[tuple[str, str]]) -> None:
    from_fields = [v for n, v in headers if n.lower() == "from"]
    sender_fields = [v for n, v in headers if n.lower() == "sender"]
    if len(from_fields) != 1:
        raise MessageError(
            f"exactly one From field is required, found {len(from_fields)}"
        )
    if len(sender_fields) > 1:
        raise MessageError(
            f"at most one Sender field is allowed, found {len(sender_fields)}"
        )
    authors = count_mailboxes(from_fields[0])
    if authors > 1 and not sender_fields:
        raise MessageError(
            "Sender field is required when From contains more than "
            "one mailbox (RFC 5322 section 3.6.2)"
        )
    if sender_fields and count_mailboxes(sender_fields[0]) != 1:
        raise MessageError("Sender field must contain exactly one mailbox")


def emit_message(headers: list[tuple[str, str]], body: bytes = b"") -> bytes:
    """Render headers and body to wire bytes within RFC 5322 limits."""
    _check_from_sender(headers)
    _check_crlf(body)
    out_lines: list[bytes] = []
    for name, value in headers:
        if not name or any(ord(c) < 33 or ord(c) > 126 or c == ":" for c in name):
            raise MessageError(f"invalid header field name: {name!r}")
        if "\r" in value or "\n" in value:
            raise MessageError("bare CR/LF in header value to emit")
        if any(ord(c) > 126 and c not in "\t" for c in value):
            raise MessageError("non-ASCII character in header value to emit")
        line = (
            f"{name}:{value}" if value.startswith((" ", "\t")) else f"{name}: {value}"
        )
        out_lines.extend(_fold(line))
    for line in body.split(b"\r\n"):
        if len(line) > MAX_LINE:
            raise MessageError("body line over the 998-octet ceiling")
    head = b"\r\n".join(out_lines)
    return head + b"\r\n\r\n" + body


def _fold(line: str) -> list[bytes]:
    """Fold at WSP so physical lines fit the 78-octet recommendation.

    A single token longer than the ceiling cannot be folded and is an
    error rather than an over-long line on the wire.
    """
    if len(line) <= RECOMMENDED_LINE:
        return [line.encode("ascii")]
    folded: list[bytes] = []
    rest = line
    while len(rest) > RECOMMENDED_LINE:
        cut = rest.rfind(" ", 0, RECOMMENDED_LINE + 1)
        if cut <= 0:
            if len(rest) > MAX_LINE:
                raise MessageError("unfoldable header line over 998 octets")
            break
        folded.append(rest[:cut].encode("ascii"))
        rest = rest[cut:]  # continuation keeps its leading WSP
    folded.append(rest.encode("ascii"))
    return folded
