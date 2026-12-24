#!/usr/bin/env python3
"""RFC 9651 Structured Field Values for new headers (issue #24591).

New custom HTTP headers/trailers must be Structured Fields
(List / Dictionary / Item) with strict fail-closed parsing.
Date (@...) and Display String (%"...") types are RFC 9651
additions: emitting them to an RFC 8941-only peer breaks interop,
so they require an explicit peer-capability note.

This is a strict subset parser: integer, decimal, string, token,
boolean, byte sequence, date, display string, parameters,
lists and dictionaries. Anything unrecognized raises ValueError
(fail closed) rather than being passed through.
"""
import base64
import re

_TOKEN = re.compile(r"^[A-Za-z*][A-Za-z0-9!#$%&'*+\-.^_`|~:/]*$")
_KEY = re.compile(r"^[a-z*][a-z0-9_\-.*]*$")
_INT = re.compile(r"^-?\d{1,15}$")
_DEC = re.compile(r"^-?\d{1,12}\.\d{1,3}$")


def parse_bare_item(text):
    """Parse one bare item; returns (kind, value). Fail closed."""
    if not text:
        raise ValueError("empty item")
    if text in ("?0", "?1"):
        return "boolean", text == "?1"
    if text.startswith('"'):
        if len(text) < 2 or not text.endswith('"'):
            raise ValueError(f"unterminated string {text!r}")
        inner = text[1:-1]
        if any(ord(c) < 0x20 or ord(c) > 0x7e for c in inner):
            raise ValueError("string contains non-printable/obs-text")
        return "string", inner.replace('\\"', '"').replace("\\\\", "\\")
    if text.startswith("%\""):
        if len(text) < 3 or not text.endswith('"'):
            raise ValueError("unterminated display string")
        return "display-string", text[2:-1]
    if text.startswith("@"):
        if not _INT.match(text[1:]):
            raise ValueError(f"bad date {text!r}")
        return "date", int(text[1:])
    if text.startswith(":"):
        if len(text) < 2 or not text.endswith(":"):
            raise ValueError("unterminated byte sequence")
        try:
            return "bytes", base64.b64decode(text[1:-1], validate=True)
        except Exception as exc:
            raise ValueError(f"bad byte sequence: {exc}") from exc
    if _INT.match(text):
        return "integer", int(text)
    if _DEC.match(text):
        return "decimal", float(text)
    if _TOKEN.match(text):
        return "token", text
    raise ValueError(f"unrecognized structured-field item {text!r}")


def _split_top(text, sep=","):
    parts, depth, in_str, cur = [], 0, False, ""
    for ch in text:
        if ch == '"' and not cur.endswith("\\"):
            in_str = not in_str
        if not in_str:
            if ch == "(":
                depth += 1
            elif ch == ")":
                depth -= 1
            elif ch == sep and depth == 0:
                parts.append(cur.strip())
                cur = ""
                continue
        cur += ch
    if in_str or depth != 0:
        raise ValueError("unbalanced structured field value")
    if cur.strip():
        parts.append(cur.strip())
    return parts


def parse_item(text):
    """Item with optional ;parameters. Returns (kind, value, params)."""
    segments = _split_top(text, ";")
    if not segments:
        raise ValueError("empty item")
    kind, value = parse_bare_item(segments[0])
    params = {}
    for seg in segments[1:]:
        if "=" in seg:
            k, v = seg.split("=", 1)
            params[k.strip()] = parse_bare_item(v.strip())
        else:
            params[seg.strip()] = ("boolean", True)
        if not _KEY.match(list(params)[-1]):
            raise ValueError(f"bad parameter key in {seg!r}")
    return kind, value, params


def parse_list(text):
    if not text.strip():
        return []
    return [parse_item(p) for p in _split_top(text)]


def parse_dictionary(text):
    result = {}
    if not text.strip():
        return result
    for member in _split_top(text):
        if "=" in member:
            k, v = member.split("=", 1)
            if not _KEY.match(k.strip()):
                raise ValueError(f"bad dictionary key {k!r}")
            result[k.strip()] = parse_item(v.strip())
        else:
            if not _KEY.match(member):
                raise ValueError(f"bad dictionary key {member!r}")
            result[member] = ("boolean", True, {})
    return result


def check_header_definition(defn):
    """Findings for a proposed new custom header/trailer."""
    findings = []
    name = defn.get("name", "")
    if not re.match(r"^[a-z0-9-]+$", name):
        findings.append(f"header name {name!r} must be lowercase token")
    if name.startswith("x-"):
        findings.append("x- prefix is deprecated for new headers")
    if defn.get("type") not in ("list", "dictionary", "item"):
        findings.append(
            "new headers must declare a Structured Fields type "
            "(list/dictionary/item), not free-form text")
    if not defn.get("fail_closed_parser", False):
        findings.append("parser must fail closed on invalid values")
    types = set(defn.get("value_types") or [])
    if types & {"date", "display-string"} and \
            not defn.get("rfc9651_peer_note", False):
        findings.append(
            "Date/Display String are RFC 9651 additions: emitting "
            "them needs an RFC 8941 interop note / peer capability")
    return findings


def main():
    assert parse_item("42;foo=bar")[1] == 42
    assert parse_dictionary("a=1, b=?0")["b"][1] is False
    assert len(parse_list('"x", token, ?1')) == 3
    try:
        parse_item("not a valid item!!")
        raise AssertionError("should have failed closed")
    except ValueError:
        pass
    print("http-structured-fields-rfc9651 ok: strict parse, "
          "fail closed")


if __name__ == "__main__":
    main()
