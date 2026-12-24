"""RFC 2231/8187 filename parameter conformance helper (issue #27430).

HTTP Content-Disposition uses the RFC 8187 single ``filename*``
ext-value (charset'lang'percent-encoded, attr-char rules) and forbids
RFC 2231 ``*0``/``*1`` continuations; MIME parts allow continuations,
where the charset/language prefix may appear only on the first
encoded segment (``filename*0*``).

Grounded in doc/20261217194804_research_supplement-rfc2231-mime-parameter-continuations-charset-language/README.md
(batch 21513-b313 Track C, cells C415-C417). Refs #21513, #18437, #20785.
Library module; no command line (operator-script contract #3352).
"""
from __future__ import annotations

import re
from urllib.parse import quote_from_bytes, unquote_to_bytes

_ATTR_CHAR = re.compile(r"^[A-Za-z0-9!#$&+\-.^_`|~]+$")
_PARAM = re.compile(r';\s*([A-Za-z0-9!#$&+\-.^_`|~*]+)\s*=\s*'
                    r'("(?:[^"\\]|\\.)*"|[^;]*)')


def _params(header: str) -> dict[str, str]:
    out: dict[str, str] = {}
    for name, value in _PARAM.findall(header):
        value = value.strip()
        if value.startswith('"') and value.endswith('"') and len(value) >= 2:
            value = re.sub(r"\\(.)", r"\1", value[1:-1])
        key = name.lower()
        if key in out:
            raise ValueError(f"duplicate parameter {key}")
        out[key] = value
    return out


def _decode_ext_value(value: str) -> str:
    parts = value.split("'", 2)
    if len(parts) != 3 or not parts[0]:
        raise ValueError("ext-value must be charset'lang'value")
    charset, _lang, encoded = parts
    for ch in encoded:
        if ch != "%" and not _ATTR_CHAR.match(ch):
            raise ValueError(f"non-attr-char {ch!r} must be percent-encoded")
    if re.search(r"%(?![0-9A-Fa-f]{2})", encoded):
        raise ValueError("malformed percent-encoding")
    try:
        return unquote_to_bytes(encoded).decode(charset)
    except (LookupError, UnicodeDecodeError) as exc:
        raise ValueError(f"cannot decode ext-value as {charset}") from exc


def encode_rfc8187(value: str, charset: str = "UTF-8") -> str:
    safe = "!#$&+-.^_`|~"
    return f"{charset}''{quote_from_bytes(value.encode(charset), safe=safe)}"


def parse_http_filename(header: str) -> str | None:
    """RFC 8187: filename* wins; continuations are forbidden in HTTP."""
    params = _params(header)
    for key in params:
        if re.fullmatch(r"filename\*\d+\*?", key):
            raise ValueError("RFC 2231 continuations forbidden in HTTP")
    if "filename*" in params:
        return _decode_ext_value(params["filename*"])
    return params.get("filename")


def parse_mime_filename(header: str) -> str | None:
    """RFC 2231: assemble filename*0[*], filename*1[*], ... in order."""
    params = _params(header)
    segments: dict[int, tuple[bool, str]] = {}
    for key, value in params.items():
        match = re.fullmatch(r"filename\*(\d+)(\*?)", key)
        if match:
            segments[int(match.group(1))] = (bool(match.group(2)), value)
    if not segments:
        if "filename*" in params:
            return _decode_ext_value(params["filename*"])
        return params.get("filename")
    if "filename*" in params or "filename" in params:
        raise ValueError("cannot mix single filename with continuations")
    if sorted(segments) != list(range(len(segments))):
        raise ValueError("continuation segments must start at 0, no gaps")
    charset = "utf-8"
    raw = b""
    for index in sorted(segments):
        encoded, value = segments[index]
        if encoded and index == 0:
            parts = value.split("'", 2)
            if len(parts) != 3 or not parts[0]:
                raise ValueError("filename*0* must carry charset'lang' prefix")
            charset = parts[0]
            raw += unquote_to_bytes(parts[2])
        elif encoded:
            if "'" in value:
                raise ValueError("charset prefix only allowed on filename*0*")
            if re.search(r"%(?![0-9A-Fa-f]{2})", value):
                raise ValueError("malformed percent-encoding")
            raw += unquote_to_bytes(value)
        else:
            raw += value.encode("ascii", "strict")
    try:
        return raw.decode(charset)
    except (LookupError, UnicodeDecodeError) as exc:
        raise ValueError(f"cannot decode filename as {charset}") from exc
