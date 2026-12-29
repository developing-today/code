#!/usr/bin/env python3
"""CDDL RFC 9682 grammar-extension checker (#26994).

RFC 9682 extends CDDL (RFC 8610) ahead of CDDL 2.0 modular schemas:
empty data models (``empty = {}`` / ``()`` groups with no members),
non-literal tag numbers (``#6.<typename>(...)``) and simple values
(``#7.<name>``), and unified string-literal escapes shared between text
and byte strings.  Tooling written against RFC 8610 alone rejects or
misreads all three.  This module checks a CDDL document for correct use
of the extensions and flags malformed forms, so schemas can adopt them
before the full 2.0 tooling lands.  Complements cddl_schema_check (#25948).
"""

from __future__ import annotations

import re

# #6.<literal-or-name>(...) tag, #7.<literal-or-name> simple value
_TAG = re.compile(r"#6\.([0-9]+|[A-Za-z][\w.-]*)\s*\(")
_SIMPLE = re.compile(r"#7\.([0-9]+|[A-Za-z][\w.-]*)")
_BAD_TAG = re.compile(r"#6\.(?![0-9A-Za-z])")
_STRING = re.compile(r'"(?:[^"\\]|\\.)*"')
# Unified escapes: \" \\ \/ \b \f \n \r \t \uXXXX \u{...} \xXX (byte strings)
_ESCAPE = re.compile(
    r"\\(u\{[0-9A-Fa-f]{1,6}\}|u[0-9A-Fa-f]{4}|x[0-9A-Fa-f]{2}|[\"\\/bfnrt])"
)
_ANY_ESCAPE = re.compile(r"\\.")


def check_escapes(literal):
    """Findings for one quoted string literal's escape sequences."""
    findings = []
    body = literal[1:-1]
    pos = 0
    for m in _ANY_ESCAPE.finditer(body):
        if not _ESCAPE.match(body, m.start()):
            findings.append(
                (
                    "error",
                    f"invalid escape {m.group(0)!r} in {literal!r}; RFC 9682 "
                    'unified escapes are \\" \\\\ \\/ \\b \\f \\n \\r \\t '
                    "\\uXXXX \\u{...} \\xXX",
                )
            )
        pos = m.end()
    for m in re.finditer(r"\\u\{([0-9A-Fa-f]+)\}", body):
        if int(m.group(1), 16) > 0x10FFFF:
            findings.append(
                ("error", f"\\u{{{m.group(1)}}} exceeds U+10FFFF in {literal!r}")
            )
    return findings


def check(document):
    """Return (severity, message) findings for a CDDL document."""
    findings = []
    # Strip comments and strings before structural checks.
    no_strings = _STRING.sub('""', document)
    code = re.sub(r";[^\n]*", "", no_strings)

    for open_c, close_c in (("(", ")"), ("{", "}"), ("[", "]")):
        if code.count(open_c) != code.count(close_c):
            findings.append(
                (
                    "error",
                    f"unbalanced {open_c}{close_c}: {code.count(open_c)} open "
                    f"vs {code.count(close_c)} close",
                )
            )

    if _BAD_TAG.search(code):
        findings.append(
            (
                "error",
                "#6. tag with neither literal number nor type name "
                "(RFC 9682 allows #6.<typename>(...))",
            )
        )
    for m in re.finditer(r"#([0-9])\.", code):
        if m.group(1) not in "67":
            findings.append(
                (
                    "error",
                    f"#{m.group(1)}. is not a CDDL major type with a "
                    "tag/simple-value suffix (only #6. and #7.)",
                )
            )

    # Empty data models are legal under RFC 9682; an empty rule body is not.
    for m in re.finditer(r"(?m)^\s*([A-Za-z][\w.-]*)\s*=\s*$", code):
        findings.append(
            (
                "error",
                f"rule {m.group(1)!r} has an empty body; an empty data model "
                "is written {} or (), not nothing",
            )
        )

    for m in _STRING.finditer(document):
        findings.extend(check_escapes(m.group(0)))
    return findings


def extensions_used(document):
    """Which RFC 9682 extensions a document uses (for adoption audits)."""
    code = re.sub(r";[^\n]*", "", _STRING.sub('""', document))
    return {
        "empty_model": bool(re.search(r"\{\s*\}|\(\s*\)", code)),
        "named_tag": any(not m.group(1).isdigit() for m in _TAG.finditer(code)),
        "named_simple": any(not m.group(1).isdigit() for m in _SIMPLE.finditer(code)),
        "unified_escape": bool(re.search(r"\\u\{|\\x[0-9A-Fa-f]{2}", document)),
    }


def _self_check():
    doc = 'empty = {}\nthing = #6.uuid(bstr)\nflag = #7.true\ns = "a\\u{1F600}"'
    assert check(doc) == [], check(doc)
    used = extensions_used(doc)
    assert all(used.values()), used
    assert check("x = #6.(int)") != []
    assert check(r's = "\q"') != []
    print("cddl_rfc9682_check self-check ok")


if __name__ == "__main__":
    _self_check()
