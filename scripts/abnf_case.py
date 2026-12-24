"""ABNF literal case rules: RFC 5234 vs RFC 7405 (#27189).

RFC 5234 quoted strings are case-insensitive (ASCII letters only).
RFC 7405 adds %s"..." for case-sensitive and %i"..." to state the
insensitive default explicitly. Incremental alternatives (rulename =/)
aggregate onto the original definition instead of replacing it, which
is how updating RFCs extend a rule.
"""

import re

_LITERAL = re.compile(r'^(?:%([sSiI]))?"([^"]*)"$')
_RULE = re.compile(r"^([A-Za-z][A-Za-z0-9-]*)\s*(=/|=)\s*(.+)$")


def _fold(ch):
    return ch.lower() if "A" <= ch <= "Z" else ch


def parse_literal(token):
    """Return (sensitive, value) for an ABNF quoted literal token."""
    m = _LITERAL.match(token.strip())
    if not m:
        raise ValueError(f"not an ABNF quoted literal: {token!r}")
    prefix, value = m.group(1), m.group(2)
    return (bool(prefix) and prefix.lower() == "s", value)


def match_prefix(token, text):
    """Consumed length if `text` starts with the literal, else None."""
    sensitive, value = parse_literal(token)
    if len(text) < len(value):
        return None
    head = text[: len(value)]
    if sensitive:
        return len(value) if head == value else None
    if all(_fold(a) == _fold(b) for a, b in zip(head, value)):
        return len(value)
    return None


def matches(token, text):
    return match_prefix(token, text) == len(text)


def check_intent(token, *, case_sensitive):
    """Errors when a spec literal does not encode the intended casing."""
    sensitive, _ = parse_literal(token)
    if case_sensitive and not sensitive:
        return [
            f"{token}: bare/%i literal is case-insensitive (RFC 5234); "
            'use %s"..." for case-sensitive matching (RFC 7405)'
        ]
    if not case_sensitive and sensitive:
        return [f"{token}: %s literal rejects case variants the grammar allows"]
    return []


def aggregate_rules(lines):
    """Aggregate `name = alt` and `name =/ alt` definitions.

    Returns (rules, errors): rules maps a lower-cased rule name (ABNF
    rule names are case-insensitive) to its alternatives in order.
    An incremental alternative with no prior definition, and a second
    plain definition, are both errors rather than silent overwrites.
    """
    rules = {}
    errors = []
    for raw in lines:
        line = raw.split(";", 1)[0].strip()
        if not line:
            continue
        m = _RULE.match(line)
        if not m:
            errors.append(f"unparsable rule line: {raw.strip()!r}")
            continue
        name, op, alt = m.group(1).lower(), m.group(2), m.group(3).strip()
        if op == "=":
            if name in rules:
                errors.append(
                    f"{name}: redefined with '='; use '=/' to add alternatives"
                )
                continue
            rules[name] = [alt]
        else:
            if name not in rules:
                errors.append(f"{name}: '=/' with no prior '=' definition")
                continue
            rules[name].append(alt)
    return rules, errors
