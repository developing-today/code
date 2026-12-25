#!/usr/bin/env python3
"""RFC 7694 client-initiated content-encoding helpers (#26554).

RFC 7694 lets a server advertise, in a ``415 Unsupported Media
Type`` response, the request content-codings it is willing to
accept, via an ``Accept-Encoding`` header field (the request-side
mirror of the response negotiation in RFC 9110 section 12.5.3).

* ``parse_accept_encoding`` parses codings with optional qvalues;
  malformed qvalues and duplicate codings are errors, not guesses.
* ``negotiate`` picks the coding a client should use: highest
  client qvalue among server-supported codings, server order
  breaking ties.  ``q=0`` means "not acceptable"; ``*`` matches
  any coding not explicitly listed; ``identity`` is acceptable
  unless refused explicitly (``identity;q=0``) or by ``*;q=0``
  with no explicit identity entry.
* ``evaluate_request`` is the server decision for one request:
  an unsupported ``Content-Encoding`` yields 415 plus the
  ``Accept-Encoding`` advertisement; a supported (or absent /
  identity) encoding is accepted.  The server never silently
  decodes an encoding it did not advertise.
"""

import re

_TOKEN = re.compile(r"^[!#$%&'*+\-.^_`|~0-9A-Za-z]+$")
_QVALUE = re.compile(r"^(?:0(?:\.\d{0,3})?|1(?:\.0{0,3})?)$")


def parse_accept_encoding(value):
    """Parse an Accept-Encoding value into [(coding, q), ...]."""
    entries = []
    seen = set()
    for part in str(value or "").split(","):
        part = part.strip()
        if not part:
            continue
        pieces = [piece.strip() for piece in part.split(";")]
        coding = pieces[0].lower()
        if coding != "*" and not _TOKEN.match(coding):
            raise ValueError(f"invalid content-coding token {pieces[0]!r}")
        if coding in seen:
            raise ValueError(f"duplicate content-coding {coding!r}")
        seen.add(coding)
        q = 1.0
        for param in pieces[1:]:
            if not param:
                continue
            name, sep, raw = param.partition("=")
            if name.strip().lower() != "q" or not sep:
                raise ValueError(f"unsupported Accept-Encoding parameter {param!r}")
            raw = raw.strip()
            if not _QVALUE.match(raw):
                raise ValueError(f"invalid qvalue {raw!r}")
            q = float(raw)
        entries.append((coding, q))
    return entries


def format_accept_encoding(codings):
    """Format the server's 415 advertisement, in preference order."""
    normalized = []
    for coding in codings:
        coding = str(coding).strip().lower()
        if coding != "*" and not _TOKEN.match(coding):
            raise ValueError(f"invalid content-coding token {coding!r}")
        if coding not in normalized:
            normalized.append(coding)
    return ", ".join(normalized)


def _client_q(entries, coding):
    explicit = dict(entries)
    if coding in explicit:
        return explicit[coding]
    if "*" in explicit:
        return explicit["*"]
    if coding == "identity":
        return 1.0
    return 0.0


def negotiate(client_value, server_codings):
    """Pick the coding to send, or None if none is acceptable.

    *client_value* is an Accept-Encoding string (or pre-parsed
    entries); *server_codings* is the server's preference order.
    """
    entries = (
        parse_accept_encoding(client_value)
        if isinstance(client_value, str)
        else list(client_value)
    )
    best = None
    for coding in server_codings:
        coding = str(coding).strip().lower()
        q = _client_q(entries, coding)
        if q <= 0:
            continue
        if best is None or q > best[1]:
            best = (coding, q)
    return best[0] if best else None


def evaluate_request(content_encoding, server_codings):
    """Server decision for a request's Content-Encoding.

    Returns ``(accepted, status, headers)``.  Unsupported
    encodings get 415 with the RFC 7694 advertisement; absent or
    identity encoding is always accepted (identity is the
    unencoded form, and refusing it is a negotiation outcome,
    not a decode failure).
    """
    supported = [str(c).strip().lower() for c in server_codings]
    coding = str(content_encoding or "identity").strip().lower()
    if coding in ("", "identity") or coding in supported:
        return True, 200, {}
    return False, 415, {"Accept-Encoding": format_accept_encoding(supported)}
