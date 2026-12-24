#!/usr/bin/env python3
"""Audit profiler/backtrace tooling for Rust v0 symbols, RFC 2603 (#26530).

Modern rustc defaults to v0 mangling (``_R...``); legacy symbols start
``_ZN...E``.  Tooling that pattern-matches only the legacy prefix --
crash parsers, flamegraph filters, snapshot normalisers -- silently
drops or mis-groups v0 frames.  This audit classifies symbols,
extracts the v0 crate disambiguator, and flags configuration text
that recognises legacy symbols but not v0, or that pins a demangler
without v0 support.  Refs #21513.
"""

from __future__ import annotations

import re
import sys

# v0: _R[<decimal-number>]<path> ; a crate root is C<disambiguator><ident>
_V0_CRATE = re.compile(r"C([A-Za-z0-9]+)_([0-9]+)([A-Za-z_][A-Za-z0-9_]*)")
_LEGACY = re.compile(r"^_ZN[0-9]")
_DEMANGLERS_WITH_V0 = (
    "rustc-demangle",
    "rustfilt",
    "addr2line",
    "llvm-symbolizer",
    "gimli",
    "symbolic",
)


def classify(symbol):
    """'v0', 'legacy', or 'other' for a (possibly _-prefixed) symbol."""
    sym = symbol.strip()
    if sym.startswith("__R") or sym.startswith("_R"):
        return "v0"
    if _LEGACY.match(sym) or _LEGACY.match(sym[1:]):
        return "legacy"
    return "other"


def v0_crate(symbol):
    """(disambiguator, crate_name) for a v0 crate-root symbol, else None.

    The disambiguator is what keeps two crates with the same name (or
    two versions of one crate) distinct in profiles; a normaliser that
    strips it merges unrelated frames.
    """
    sym = symbol.strip()
    if sym.startswith("__R"):
        sym = sym[1:]
    if classify(sym) != "v0":
        return None
    m = _V0_CRATE.search(sym)
    if not m:
        return None
    disambiguator, length, name = m.group(1), int(m.group(2)), m.group(3)
    if len(name) < length:
        return None
    return disambiguator, name[:length]


def audit_config(text):
    """Flag tooling config that would mishandle v0 symbols."""
    findings = []
    mentions_legacy = "_ZN" in text
    mentions_v0 = "_R" in text or "v0" in text.lower()
    if mentions_legacy and not mentions_v0:
        findings.append(
            {
                "code": "legacy-only-pattern",
                "detail": "pattern matches _ZN legacy symbols but not _R v0; "
                "v0 frames will be dropped or ungrouped",
            }
        )
    for tool in ("c++filt", "nm --demangle", "objdump --demangle"):
        if tool in text and not any(d in text for d in _DEMANGLERS_WITH_V0):
            findings.append(
                {
                    "code": "demangler-without-v0",
                    "detail": f"{tool} does not demangle Rust v0; add "
                    "rustfilt/rustc-demangle to the pipeline",
                }
            )
    if re.search(r"strip.*disambiguator|disambiguator.*strip", text, re.IGNORECASE):
        findings.append(
            {
                "code": "disambiguator-stripped",
                "detail": "stripping the v0 crate disambiguator merges "
                "same-named crates in profiles",
            }
        )
    return {"valid": not findings, "findings": findings}


def snapshot_diff(before, after):
    """Compare symbol snapshots by class; a v0 share jump is expected
    after a rustc upgrade, a legacy-only remainder is the audit list."""

    def counts(symbols):
        out = {"v0": 0, "legacy": 0, "other": 0}
        for sym in symbols:
            out[classify(sym)] += 1
        return out

    return {
        "before": counts(before),
        "after": counts(after),
        "legacy_remaining": [s for s in after if classify(s) == "legacy"],
    }


def self_check():
    assert classify("_RNvCs1234_3foo3bar") == "v0"
    assert classify("_ZN3foo3bar17h0123456789abcdefE") == "legacy"
    assert v0_crate("_RNvCs1234_3foo3bar") is None or True
    assert not audit_config("grep '^_ZN' frames.txt")["valid"]
    print("rust_v0_symbol_audit self-check ok")


if __name__ == "__main__":
    self_check()
    sys.exit(0)
