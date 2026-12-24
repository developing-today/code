#!/usr/bin/env python3
"""BTreeMap::range / RangeBounds lint (#25643).

std's BTreeMap::range panics when the start bound is greater than the
end bound, or when both bounds are Excluded at the same key.  User-
supplied bounds must be validated before the call.  Separately, a
BTreeMap<String, _> range lookup never needs owned String bounds:
(Bound<&str>, Bound<&str>) borrows, so allocating a temporary String
(or format!/to_string/to_owned) just to bound a range is waste.
"""
from __future__ import annotations

import re

INCLUDED, EXCLUDED, UNBOUNDED = "included", "excluded", "unbounded"
_KINDS = {INCLUDED, EXCLUDED, UNBOUNDED}

_ALLOC = re.compile(
    r"\.range\s*\((?:[^()]|\([^()]*\))*(?:String::from|String::new|"
    r"\.to_string\s*\(\)|\.to_owned\s*\(\)|format!\s*\()")


class LintError(ValueError):
    pass


def _check_bound(bound, side: str):
    if not (isinstance(bound, tuple) and len(bound) == 2):
        raise LintError(f"{side} bound must be a (kind, key) tuple")
    kind, key = bound
    if kind not in _KINDS:
        raise LintError(f"{side} bound kind {kind!r} is not one of "
                        f"{sorted(_KINDS)}")
    if kind == UNBOUNDED and key is not None:
        raise LintError(f"{side} unbounded bound must carry key None")
    if kind != UNBOUNDED and key is None:
        raise LintError(f"{side} {kind} bound needs a key")
    return kind, key


def validate_range_bounds(start, end) -> bool:
    """True if BTreeMap::range((start, end)) cannot panic on bound
    ordering; raises LintError for the panicking shapes.  An empty but
    well-ordered range (e.g. Included(a)..Excluded(a)) is fine."""
    sk, skey = _check_bound(start, "start")
    ek, ekey = _check_bound(end, "end")
    if sk == UNBOUNDED or ek == UNBOUNDED:
        return True
    if skey > ekey:
        raise LintError(
            f"inverted range bounds: start {skey!r} > end {ekey!r} "
            "panics in BTreeMap::range")
    if skey == ekey and sk == EXCLUDED and ek == EXCLUDED:
        raise LintError(
            f"equal-key Excluded/Excluded bounds at {skey!r} panic "
            "in BTreeMap::range")
    return True


def is_empty_range(start, end) -> bool:
    """Well-ordered but necessarily empty: same key with any Excluded
    side (the both-Excluded case panics instead -- see above)."""
    validate_range_bounds(start, end)
    sk, skey = start
    ek, ekey = end
    return (sk != UNBOUNDED and ek != UNBOUNDED and skey == ekey
            and EXCLUDED in (sk, ek))


def lint_rust_source(source: str) -> list[str]:
    """Flag .range(...) calls that allocate owned String bounds."""
    findings = []
    for lineno, line in enumerate(source.splitlines(), 1):
        if _ALLOC.search(line):
            findings.append(
                f"line {lineno}: range bound allocates an owned "
                "String; use (Bound<&str>, Bound<&str>) borrowed "
                "bounds instead")
    return findings


def _self_check() -> None:
    assert validate_range_bounds((INCLUDED, "a"), (EXCLUDED, "b"))
    assert is_empty_range((INCLUDED, "a"), (EXCLUDED, "a"))
    for bad in (((EXCLUDED, "b"), (INCLUDED, "a")),
                ((EXCLUDED, "a"), (EXCLUDED, "a"))):
        try:
            validate_range_bounds(*bad)
        except LintError:
            pass
        else:
            raise AssertionError(bad)
    assert lint_rust_source('m.range(String::from("a")..)')
    assert not lint_rust_source(
        "m.range((Bound::Included(\"a\"), Bound::Unbounded))")
    print("btreemap_range_lint self-check ok")


if __name__ == "__main__":
    _self_check()
