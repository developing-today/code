#!/usr/bin/env python3
"""RFC 3986 URI parsing audit helpers — issue #27271.

Pins the rules parsers most often get wrong: split on literal
delimiters *before* percent-decoding (so %2F and %40 stay data, never
become separators), preserve empty-vs-absent authority, validate
bracketed IPv6 literals, and bound dot-segment removal so a path
cannot traverse above its root.
"""

from __future__ import annotations

import ipaddress
import re
from dataclasses import dataclass

_SCHEME_RE = re.compile(r"^([A-Za-z][A-Za-z0-9+.-]*):(.*)$", re.DOTALL)
_PCT_RE = re.compile(r"%([0-9A-Fa-f]{2})")


class UriError(ValueError):
    pass


@dataclass(frozen=True)
class UriParts:
    scheme: str
    authority: str | None  # None = absent, "" = present but empty
    path: str
    query: str | None
    fragment: str | None


def _check_pct(text: str, where: str) -> None:
    i = text.find("%")
    while i != -1:
        if not _PCT_RE.match(text, i):
            raise UriError(f"invalid percent-encoding in {where} at {i}")
        i = text.find("%", i + 3)


def parse_uri(uri: str) -> UriParts:
    if any(ord(c) <= 0x20 or ord(c) == 0x7F for c in uri):
        raise UriError("control or space character in URI")
    m = _SCHEME_RE.match(uri)
    if not m:
        raise UriError("missing or invalid scheme")
    scheme, rest = m.group(1).lower(), m.group(2)
    fragment = None
    if "#" in rest:
        rest, fragment = rest.split("#", 1)
    query = None
    if "?" in rest:
        rest, query = rest.split("?", 1)
    authority: str | None = None
    if rest.startswith("//"):
        after = rest[2:]
        slash = after.find("/")
        if slash == -1:
            authority, path = after, ""
        else:
            authority, path = after[:slash], after[slash:]
    else:
        path = rest
    for where, part in (
        ("path", path),
        ("query", query),
        ("fragment", fragment),
        ("authority", authority),
    ):
        if part is not None:
            _check_pct(part, where)
    if authority:
        _validate_authority(authority)
    return UriParts(scheme, authority, path, query, fragment)


def _validate_authority(authority: str) -> None:
    hostport = authority.rpartition("@")[2]  # userinfo split on literal @ only
    if hostport.startswith("["):
        end = hostport.find("]")
        if end == -1:
            raise UriError("unterminated IP literal")
        literal = hostport[1:end]
        rest = hostport[end + 1 :]
        zone = None
        if "%25" in literal:
            literal, zone = literal.split("%25", 1)
            if not zone:
                raise UriError("empty zone identifier")
        try:
            ipaddress.IPv6Address(literal)
        except ValueError:
            raise UriError(f"invalid IPv6 literal {literal!r}") from None
    else:
        host, _, rest = hostport.partition(":")
        rest = ":" + rest if rest or ":" in hostport else ""
        if not host:
            raise UriError("empty host with non-empty authority")
    if rest:
        if not rest.startswith(":") or not rest[1:].isdigit():
            raise UriError("invalid port")
        if int(rest[1:]) > 65535:
            raise UriError("port out of range")


def path_segments(path: str) -> list[str]:
    """Split on literal '/' only; %2F inside a segment stays data."""
    _check_pct(path, "path")
    return path.split("/")


def decode_segment(segment: str) -> str:
    """Percent-decode one already-split segment (split-before-decode)."""
    _check_pct(segment, "segment")
    raw = _PCT_RE.sub(lambda m: chr(int(m.group(1), 16)), segment)
    return raw


def remove_dot_segments(path: str) -> str:
    """RFC 3986 section 5.2.4, with traversal bounded at the root."""
    absolute = path.startswith("/")
    out: list[str] = []
    for seg in path.split("/"):
        if seg in ("", "."):
            continue
        if seg == "..":
            if out:
                out.pop()
            elif absolute:
                continue  # cannot traverse above root
            else:
                out.append(seg)  # relative path keeps leading ../
        else:
            out.append(seg)
    result = ("/" if absolute else "") + "/".join(out)
    if path.endswith(("/", "/.", "/..")) and not result.endswith("/"):
        result += "/"
    return result or ("/" if absolute else "")


def _self_check() -> None:
    p = parse_uri("https://user%40name@example.com/a%2Fb?x=1#frag")
    assert p.authority == "user%40name@example.com"
    assert path_segments(p.path) == ["", "a%2Fb"]
    assert decode_segment("a%2Fb") == "a/b"
    assert parse_uri("file:///etc/hosts").authority == ""
    assert parse_uri("file:/etc/hosts").authority is None
    assert parse_uri("http://[2001:db8::1]:8080/").authority == "[2001:db8::1]:8080"
    assert remove_dot_segments("/a/b/../../c") == "/c"
    assert remove_dot_segments("/../../etc/passwd") == "/etc/passwd"
    print("uri_rfc3986_audit: ok")


if __name__ == "__main__":
    _self_check()
