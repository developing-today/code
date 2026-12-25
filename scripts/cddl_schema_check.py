#!/usr/bin/env python3
"""RFC 8610 CDDL schema-validation checks (#25948).

CDDL looks forgiving and is not.  The mistakes that pass review and
break a CBOR/JSON contract later:

* confusing a *type* rule (``name = type``) with a *group* rule
  (``name = ( ... )`` used inside maps/arrays) -- a group referenced
  where a type is required, or vice versa, changes the wire shape;
* occurrence indicators (``?``, ``*``, ``+``, ``{n,m}``) with
  inverted or unbounded-where-bounded ranges;
* whitespace inside range operators (``1 .. 10`` is not the range
  ``1..10``; CDDL tokenises it differently) and the inclusive
  ``..`` vs exclusive ``...`` distinction;
* control operators (``.size``, ``.bits``, ``.regexp``, ``.cbor``)
  applied to types they do not constrain.

This module validates CDDL rule text against those rules.  It is a
checker, not a full CDDL parser: it tokenises rules, classifies
them, and reports the specific contract-breaking shapes.
"""

from __future__ import annotations

import re
import sys
import textwrap
from dataclasses import dataclass, field

# Control operator -> base types it may constrain (RFC 8610 §3.8).
CONTROL_OPERATORS = {
    ".size": {"tstr", "bstr", "text", "bytes", "uint", "int", "nint"},
    ".bits": {"uint", "bstr", "bytes"},
    ".regexp": {"tstr", "text"},
    ".cbor": {"bstr", "bytes"},
    ".cborseq": {"bstr", "bytes"},
    ".within": None,  # any type
    ".and": None,
    ".lt": {"uint", "int", "nint", "float", "number"},
    ".le": {"uint", "int", "nint", "float", "number"},
    ".gt": {"uint", "int", "nint", "float", "number"},
    ".ge": {"uint", "int", "nint", "float", "number"},
    ".eq": None,
    ".ne": None,
    ".default": None,
}
PRELUDE_TYPES = {
    "any",
    "uint",
    "nint",
    "int",
    "bstr",
    "bytes",
    "tstr",
    "text",
    "float",
    "float16",
    "float32",
    "float64",
    "bool",
    "false",
    "true",
    "null",
    "nil",
    "undefined",
    "number",
    "biguint",
    "bignint",
    "bigint",
    "integer",
    "decfrac",
    "bigfloat",
    "eb64url",
    "eb64legacy",
    "eb16",
    "encoded-cbor",
    "uri",
    "b64url",
    "b64legacy",
    "regexp",
    "mime-message",
    "cbor-any",
    "date-time",
    "date",
    "time",
    "time-offset",
    "datetime",
    "duration",
    "decfrac",
}
_RULE_RE = re.compile(r"^\s*([A-Za-z][A-Za-z0-9_-]*)\s*(/=|//=|=)\s*(.*)$")
_OCCURRENCE_RE = re.compile(r"\{\s*(\d*)\s*,\s*(\d*)\s*\}")
_RANGE_WS_RE = re.compile(r"\d\s+\.\.\.?\s*\d|\d\s*\.\.\.?\s+\d")
_CONTROL_RE = re.compile(r"([A-Za-z][A-Za-z0-9_-]*)\s*(\.[a-z]+)\s*(?:\(|\")")


@dataclass
class Rule:
    name: str
    kind: str  # "type" or "group"
    body: str
    generic: bool = False


@dataclass
class Schema:
    rules: dict[str, Rule] = field(default_factory=dict)


def parse_rules(text: str) -> Schema:
    """Split CDDL text into named rules (comments stripped)."""
    lines = []
    for line in textwrap.dedent(text).splitlines():
        stripped = line.split(";", 1)[0].rstrip()
        if stripped.strip():
            lines.append(stripped)
    schema = Schema()
    current: Rule | None = None
    for line in lines:
        match = _RULE_RE.match(line)
        if match and not line[0].isspace():
            name, _assign, body = match.groups()
            body = body.strip()
            kind = "group" if body.startswith("(") else "type"
            current = Rule(
                name=name,
                kind=kind,
                body=body,
                generic="<" in name or "<" in body.split("=")[0],
            )
            schema.rules[name] = current
        elif current is not None:
            current.body += " " + line.strip()
            if current.body.strip().startswith("("):
                current.kind = "group"
    return schema


def check_schema(text: str) -> list[str]:
    """All findings for a CDDL schema text (empty = clean)."""
    findings: list[str] = []
    schema = parse_rules(text)
    if not schema.rules:
        return ["no CDDL rules found"]
    for rule in schema.rules.values():
        body = rule.body
        # Occurrence indicator bounds.
        for low, high in _OCCURRENCE_RE.findall(body):
            if low and high and int(low) > int(high):
                findings.append(
                    f"{rule.name}: occurrence {{{low},{high}}} has "
                    "lower bound above upper bound"
                )
            if not low and not high:
                findings.append(
                    f"{rule.name}: occurrence {{,}} is meaningless; "
                    "use * for zero-or-more"
                )
        if re.search(r"\?\s*\?|\*\s*\*|\+\s*\+", body):
            findings.append(f"{rule.name}: doubled occurrence indicator")
        # Range whitespace: 1 .. 10 is not a range.
        if _RANGE_WS_RE.search(body):
            findings.append(
                f"{rule.name}: whitespace around range operator; "
                "write 1..10 (inclusive) or 1...10 (exclusive) with "
                "no spaces"
            )
        for match in re.finditer(r"(\d+)\.\.\.(\d+)", body):
            if int(match.group(1)) >= int(match.group(2)):
                findings.append(
                    f"{rule.name}: exclusive range "
                    f"{match.group(1)}...{match.group(2)} is empty"
                )
        for match in re.finditer(r"(?<!\.)(\d+)\.\.(?!\.)(\d+)", body):
            if int(match.group(1)) > int(match.group(2)):
                findings.append(
                    f"{rule.name}: inclusive range "
                    f"{match.group(1)}..{match.group(2)} is inverted"
                )
        # Control operators on wrong base types.
        for base, operator in _CONTROL_RE.findall(body):
            if operator not in CONTROL_OPERATORS:
                findings.append(f"{rule.name}: unknown control operator {operator}")
                continue
            allowed = CONTROL_OPERATORS[operator]
            if allowed is not None and base in PRELUDE_TYPES and base not in allowed:
                findings.append(
                    f"{rule.name}: {operator} cannot constrain {base}; "
                    f"allowed bases: {sorted(allowed)}"
                )
        # Group referenced as a type (bare, outside parentheses context
        # is hard to prove statically; flag the clear case: a group
        # rule used as the whole body of a type rule).
        stripped = body.strip()
        if rule.kind == "type" and stripped in schema.rules:
            target = schema.rules[stripped]
            if target.kind == "group":
                findings.append(
                    f"{rule.name}: group rule {stripped} used where a "
                    "type is required; wrap it in a map/array or "
                    "redefine it as a type"
                )
        # Undefined references (excluding prelude and literals).
        for ref in re.findall(r"(?<![\w.-])([a-z][a-z0-9_-]*)(?![\w-])", body):
            if ref in PRELUDE_TYPES or ref in schema.rules:
                continue
            if ref in {"true", "false", "null"}:
                continue
            # Map keys / barewords before ':' are member names.
            if re.search(rf"\b{re.escape(ref)}\s*:", body):
                continue
            findings.append(f"{rule.name}: reference to undefined rule {ref}")
    return findings


def _self_check() -> int:
    good = """
        person = { name: tstr .size (1..64), age: uint .lt 150,
                   ? nickname: tstr, tags: [* tstr] }
        score = 0..100
    """
    assert check_schema(good) == [], check_schema(good)
    bad = 'x = { a: uint .regexp "a+" }\ny = 1 .. 10\nz = { b: {5,2} tstr }'
    assert len(check_schema(bad)) >= 3, check_schema(bad)
    print("cddl_schema_check: ok")
    return 0


if __name__ == "__main__":
    sys.exit(_self_check())
