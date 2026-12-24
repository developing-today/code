"""RFC 3987 IRI: IRI-to-URI boundary conversion conformance helper.

Covers developing-today/code#27286:

- IRI -> URI conversion (section 3.1): ucschar/iprivate characters are
  encoded as UTF-8 then percent-encoded per octet; ASCII URI characters
  pass through; existing percent-triplets are validated, not doubled.
- Bidi-control rejection (section 4.1 spoofing guidance): the explicit
  directional formatting characters U+061C, U+200E, U+200F,
  U+202A..U+202E and U+2066..U+2069 are refused in both directions,
  including when they arrive percent-encoded in a URI.
- URI -> IRI conversion (section 3.2): percent-encoded UTF-8 for
  ucschar/iprivate characters is decoded back; everything else (ASCII,
  controls, reserved) stays percent-encoded.
- Characters that are neither ucschar/iprivate nor valid URI ASCII
  (spaces, controls, ``<>"{}|\\^```) are refused rather than encoded
  silently, so a boundary bug cannot smuggle them through.

Stdlib only.
"""

from __future__ import annotations

BIDI_CONTROLS = frozenset(
    [0x061C, 0x200E, 0x200F]
    + list(range(0x202A, 0x202F))
    + list(range(0x2066, 0x206A))
)

# ASCII allowed verbatim in a URI: unreserved + reserved (RFC 3986).
_URI_ASCII = frozenset(
    "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789"
    "-._~:/?#[]@!$&'()*+,;="
)

_HEXDIGITS = frozenset("0123456789ABCDEFabcdef")


class IriError(ValueError):
    """Raised when an IRI/URI crosses the boundary illegally."""


def is_ucschar(codepoint: int) -> bool:
    """RFC 3987 ucschar production."""
    if 0xA0 <= codepoint <= 0xD7FF:
        return True
    if 0xF900 <= codepoint <= 0xFDCF or 0xFDF0 <= codepoint <= 0xFFEF:
        return True
    # Planes 1..14: x0000..xFFFD within each plane.
    if 0x10000 <= codepoint <= 0xEFFFF:
        return (codepoint & 0xFFFF) <= 0xFFFD
    return False


def is_iprivate(codepoint: int) -> bool:
    """RFC 3987 iprivate production (query component only in grammar;
    accepted here wherever the caller hands us a full IRI)."""
    return (
        0xE000 <= codepoint <= 0xF8FF
        or 0xF0000 <= codepoint <= 0xFFFFD
        or 0x100000 <= codepoint <= 0x10FFFD
    )


def _check_bidi(codepoint: int) -> None:
    if codepoint in BIDI_CONTROLS:
        raise IriError(f"bidi control U+{codepoint:04X} rejected (RFC 3987 4.1)")


def iri_to_uri(iri: str) -> str:
    """Convert an IRI to a URI per RFC 3987 section 3.1."""
    out: list[str] = []
    i = 0
    while i < len(iri):
        ch = iri[i]
        codepoint = ord(ch)
        _check_bidi(codepoint)
        if ch == "%":
            triplet = iri[i + 1 : i + 3]
            if len(triplet) != 2 or any(c not in _HEXDIGITS for c in triplet):
                raise IriError(f"invalid percent-encoding at index {i}")
            out.append("%" + triplet.upper())
            i += 3
            continue
        if codepoint < 0x80:
            if ch not in _URI_ASCII:
                raise IriError(f"character {ch!r} is not valid in a URI")
            out.append(ch)
        elif is_ucschar(codepoint) or is_iprivate(codepoint):
            for octet in ch.encode("utf-8"):
                out.append(f"%{octet:02X}")
        else:
            raise IriError(
                f"U+{codepoint:04X} is neither ucschar nor iprivate"
            )
        i += 1
    return "".join(out)


def uri_to_iri(uri: str) -> str:
    """Convert a URI to an IRI per RFC 3987 section 3.2.

    Percent-encoded sequences are decoded only when they form valid
    UTF-8 for a ucschar/iprivate character; bidi controls arriving
    percent-encoded are rejected exactly as literal ones are.
    """
    out: list[str] = []
    i = 0
    while i < len(uri):
        ch = uri[i]
        if ch != "%":
            if ord(ch) >= 0x80:
                raise IriError("non-ASCII character in URI input")
            _check_bidi(ord(ch))
            out.append(ch)
            i += 1
            continue
        # Gather a maximal run of percent-triplets and try UTF-8.
        octets = bytearray()
        j = i
        while j < len(uri) and uri[j] == "%":
            triplet = uri[j + 1 : j + 3]
            if len(triplet) != 2 or any(c not in _HEXDIGITS for c in triplet):
                raise IriError(f"invalid percent-encoding at index {j}")
            octets.append(int(triplet, 16))
            j += 3
        out.append(_decode_run(bytes(octets)))
        i = j
    return "".join(out)


def _decode_run(octets: bytes) -> str:
    """Decode one percent-encoded run, keeping non-IRI bytes encoded."""
    out: list[str] = []
    i = 0
    while i < len(octets):
        lead = octets[i]
        if lead < 0x80:
            out.append(f"%{lead:02X}")
            i += 1
            continue
        length = 2 if lead < 0xE0 else 3 if lead < 0xF0 else 4
        chunk = octets[i : i + length]
        try:
            decoded = chunk.decode("utf-8")
        except UnicodeDecodeError:
            out.append(f"%{lead:02X}")
            i += 1
            continue
        codepoint = ord(decoded)
        _check_bidi(codepoint)
        if is_ucschar(codepoint) or is_iprivate(codepoint):
            out.append(decoded)
        else:
            out.extend(f"%{b:02X}" for b in chunk)
        i += length
    return "".join(out)
