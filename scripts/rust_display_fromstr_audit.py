#!/usr/bin/env python3
"""Rust Display/FromStr round-trip & TryFrom<&str> audit (#25734).

Owned domain identifiers should round-trip: `x.to_string().parse()`
returns `x`, which needs both `Display` and `FromStr` -- one
without the other is a half-finished identifier.  Borrowed
string-wrapper validators (`struct Host<'a>(&'a str)`) should be
`TryFrom<&'a str>` (fallible, zero-copy), not `FromStr` (which
implies an owned parse and usually allocates) and never
`From<&str>` (infallible, so validation is silently skipped).
`FromStr` with `Err = ()` or `Err = String` throws away the reason
a parse failed.  Every round-tripping type needs a test that
actually names it.
"""
from __future__ import annotations

import re

IMPL_RE = re.compile(
    r"impl(?:<[^>]*>)?\s+(Display|FromStr|TryFrom<[^>]+>|From<[^>]+>)"
    r"\s+for\s+([A-Za-z_][\w]*)")
STRUCT_RE = re.compile(
    r"struct\s+([A-Za-z_][\w]*)(?:<'a>)?\s*\(\s*(?:pub\s*)?"
    r"(String|&'a\s+str|&str)\s*\)")
ERR_RE = re.compile(
    r"impl(?:<[^>]*>)?\s+FromStr\s+for\s+([A-Za-z_][\w]*)"
    r"\s*\{[^}]*?type\s+Err\s*=\s*([^;]+);", re.S)


def _impls(source):
    found = {}
    for m in IMPL_RE.finditer(source):
        trait, name = m.group(1), m.group(2)
        found.setdefault(name, set()).add(trait)
    return found


def _wrappers(source):
    """name -> 'owned' (String) or 'borrowed' (&str)."""
    out = {}
    for m in STRUCT_RE.finditer(source):
        out[m.group(1)] = "owned" if m.group(2) == "String" \
            else "borrowed"
    return out


def audit_source(source, tests=""):
    findings = []
    impls = _impls(source)
    wrappers = _wrappers(source)
    for name, kind in sorted(wrappers.items()):
        traits = impls.get(name, set())
        has_display = "Display" in traits
        has_fromstr = "FromStr" in traits
        has_tryfrom_str = any(
            t.startswith("TryFrom<") and "str" in t for t in traits)
        has_from_str = any(
            t.startswith("From<") and "str" in t for t in traits)
        if has_from_str:
            findings.append(f"{name}:infallible-from-str-validator")
        if kind == "borrowed":
            if has_fromstr and not has_tryfrom_str:
                findings.append(f"{name}:borrowed-wrapper-fromstr")
            if not has_tryfrom_str and not has_from_str:
                findings.append(f"{name}:borrowed-wrapper-no-tryfrom")
        if kind == "owned":
            if has_display and not has_fromstr:
                findings.append(f"{name}:display-without-fromstr")
            if has_fromstr and not has_display:
                findings.append(f"{name}:fromstr-without-display")
            if has_display and has_fromstr and tests \
                    and name not in tests:
                findings.append(f"{name}:no-roundtrip-test")
    for m in ERR_RE.finditer(source):
        name, err = m.group(1), m.group(2).strip()
        if err in ("()", "String"):
            findings.append(f"{name}:fromstr-err-{err}")
    return findings


def roundtrip_candidates(source):
    """Owned wrappers with both Display and FromStr -- the types a
    round-trip property test can cover today."""
    impls = _impls(source)
    return sorted(
        name for name, kind in _wrappers(source).items()
        if kind == "owned"
        and {"Display", "FromStr"} <= impls.get(name, set()))


def _self_check():
    good = """
    struct UserId(String);
    impl Display for UserId {}
    impl FromStr for UserId { type Err = ParseUserIdError; }
    struct Host<'a>(&'a str);
    impl<'a> TryFrom<&'a str> for Host<'a> {}
    """
    assert audit_source(good, tests="fn user_id_roundtrip() {} UserId") \
        == []
    assert roundtrip_candidates(good) == ["UserId"]
    bad = """
    struct Slug(String);
    impl Display for Slug {}
    struct Host<'a>(&'a str);
    impl<'a> From<&'a str> for Host<'a> {}
    """
    got = audit_source(bad)
    assert "Slug:display-without-fromstr" in got, got
    assert "Host:infallible-from-str-validator" in got, got
    print("rust_display_fromstr_audit self-check ok")


if __name__ == "__main__":
    _self_check()
