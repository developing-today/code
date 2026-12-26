#!/usr/bin/env python3
"""Rust wrapping-arithmetic audit (#25927).

Intentional two's-complement wraparound in rolling hashes, checksums
and ring-buffer counters must be spelled `Wrapping<T>` or explicit
`wrapping_*` methods, so debug builds (overflow checks on) and
release builds exhibit identical semantics instead of panicking in
one and silently wrapping in the other.
"""

import re
import sys

# Identifiers whose arithmetic is expected to wrap by design.
WRAP_NAME_RE = re.compile(
    r"\b(hash|checksum|digest|state|acc|seed|mix|ring|head|tail|"
    r"counter|seq|nonce)\w*",
    re.IGNORECASE,
)
BARE_OP_RE = re.compile(r"(\w+)\s*(\+=|-=|\*=|<<=|>>=)\s*([^;]+);")
ASSIGN_OP_RE = re.compile(r"(\w+)\s*=\s*\1\s*([+\-*])\s*([^;]+);")
SAFE_RE = re.compile(
    r"wrapping_|Wrapping|checked_|saturating_|overflowing_|rem_euclid|"
    r"%\s*\w|&\s*0x[0-9a-fA-F_]+"
)
ALLOW_OVERFLOW_RE = re.compile(r"#\[allow\([^)]*overflow")


def audit_source(text):
    """Findings for one Rust source text."""
    findings = []
    if not isinstance(text, str) or not text.strip():
        return ["source: empty Rust source, wrapping audit unverified"]
    for lineno, line in enumerate(text.splitlines(), 1):
        code = line.split("//", 1)[0]
        if ALLOW_OVERFLOW_RE.search(code):
            findings.append(
                f"line {lineno}: #[allow(overflow...)] hides the "
                "debug/release divergence; spell wrapping explicitly"
            )
            continue
        if SAFE_RE.search(code):
            continue
        for regex in (BARE_OP_RE, ASSIGN_OP_RE):
            match = regex.search(code)
            if match and WRAP_NAME_RE.match(match.group(1)):
                findings.append(
                    f"line {lineno}: bare `{match.group(2)}` on "
                    f"{match.group(1)!r} wraps in release but panics "
                    "with overflow checks; use Wrapping<T> or wrapping_*"
                )
                break
    return findings


def _self_check():
    good = "hash = hash.wrapping_mul(31).wrapping_add(byte as u64);\n"
    assert audit_source(good) == [], audit_source(good)
    bad = "hash += byte as u64;\n"
    assert len(audit_source(bad)) == 1
    assert audit_source("total += price;\n") == []
    print("rust_wrapping_arithmetic_audit self-check OK")
    return 0


if __name__ == "__main__":
    sys.exit(_self_check())
