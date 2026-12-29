#!/usr/bin/env python3
"""Inline-const compile-time invariant audit for Rust crates (#26949).

RFC 2920 inline ``const { ... }`` blocks (stable since Rust 1.79) let
two common runtime workarounds move to compile time:

* ``assert!(size_of::<T>() <= N)`` / alignment asserts that only ever
  depend on types -- these belong in ``const { assert!(...) }`` so a
  violation is a build failure, not a first-call panic;
* ``[None; N]`` / ``[value; N]`` array repeats that force a ``Copy``
  bound (or a hand-written ``array::from_fn``) -- ``[const { None }; N]``
  needs no ``Copy``.

This audit scans Rust sources for both shapes, records each candidate
site, and gives a disposition: convert (MSRV >= 1.79 confirmed) or
decline with a reason (MSRV below 1.79, or the assert depends on a
runtime value and is not a compile-time invariant at all).  Sites
already using inline const are counted so adoption is visible.
"""

from __future__ import annotations

import re
import sys
from dataclasses import dataclass
from pathlib import Path

MIN_MSRV = (1, 79, 0)

# assert!(...) mentioning only type-level facts.
_TYPE_ASSERT = re.compile(
    r"\bassert(?:_eq|_ne)?!\s*\((?P<body>[^;]*?)\)\s*;",
    re.DOTALL,
)
_TYPE_FACT = re.compile(
    r"(size_of|align_of|offset_of)::<|core::mem::|std::mem::|"
    r"\bconst\b|\bSIZE\b|\bALIGN\b"
)
# Array repeat of a non-trivial expression: [None; N], [Vec::new(); N].
_ARRAY_REPEAT = re.compile(
    r"\[\s*(?P<expr>None|[A-Za-z_][\w:]*\s*\([^)]*\)|"
    r"[A-Za-z_][\w:]*::[A-Z_][\w]*)\s*;\s*(?P<count>[^\]]+)\]"
)
_INLINE_CONST = re.compile(r"\bconst\s*\{")
_RUNTIME_HINT = re.compile(r"\bself\b|\b(?:len|is_empty|capacity)\(\)")


@dataclass
class Site:
    path: str
    line: int
    kind: str  # "type-assert" | "array-repeat"
    snippet: str
    disposition: str  # "convert" | "decline"
    reason: str


def parse_msrv(cargo_toml: str) -> tuple[int, int, int] | None:
    """``rust-version`` from a Cargo.toml, as a version tuple."""
    match = re.search(
        r'^\s*rust-version\s*=\s*"(\d+)\.(\d+)(?:\.(\d+))?"', cargo_toml, re.MULTILINE
    )
    if not match:
        return None
    return (int(match.group(1)), int(match.group(2)), int(match.group(3) or 0))


def _disposition(msrv: tuple[int, int, int] | None, runtime: bool) -> tuple[str, str]:
    if runtime:
        return "decline", "depends on a runtime value; not a compile-time invariant"
    if msrv is None:
        return "decline", "no rust-version declared; MSRV >= 1.79 unconfirmed"
    if msrv < MIN_MSRV:
        return "decline", f"MSRV {'.'.join(map(str, msrv))} < 1.79 (inline const)"
    return "convert", f"MSRV {'.'.join(map(str, msrv))} >= 1.79"


def audit_source(
    path: str, source: str, msrv: tuple[int, int, int] | None
) -> list[Site]:
    sites: list[Site] = []
    for match in _TYPE_ASSERT.finditer(source):
        body = match.group("body")
        if not _TYPE_FACT.search(body):
            continue
        # Already inside a const block / const item: converted.
        prefix = source[max(0, match.start() - 40) : match.start()]
        if "const" in prefix.rsplit(";", 1)[-1]:
            continue
        runtime = bool(_RUNTIME_HINT.search(body))
        disposition, reason = _disposition(msrv, runtime)
        sites.append(
            Site(
                path=path,
                line=source.count("\n", 0, match.start()) + 1,
                kind="type-assert",
                snippet=" ".join(match.group(0).split())[:120],
                disposition=disposition,
                reason=reason,
            )
        )
    for match in _ARRAY_REPEAT.finditer(source):
        prefix = source[max(0, match.start() - 16) : match.start()]
        if "const" in prefix:
            continue  # [const { ... }; N] already
        disposition, reason = _disposition(msrv, runtime=False)
        sites.append(
            Site(
                path=path,
                line=source.count("\n", 0, match.start()) + 1,
                kind="array-repeat",
                snippet=" ".join(match.group(0).split())[:120],
                disposition=disposition,
                reason=reason,
            )
        )
    return sites


def count_inline_const(source: str) -> int:
    return len(_INLINE_CONST.findall(source))


def audit_tree(root: Path) -> tuple[list[Site], int]:
    """Scan a tree; MSRV is read from the nearest Cargo.toml per crate."""
    sites: list[Site] = []
    adopted = 0
    msrv_cache: dict[Path, tuple[int, int, int] | None] = {}
    for rs in sorted(root.rglob("*.rs")):
        if "target" in rs.parts:
            continue
        crate_root = rs.parent
        while crate_root != root.parent and not (crate_root / "Cargo.toml").exists():
            crate_root = crate_root.parent
        if crate_root not in msrv_cache:
            toml = crate_root / "Cargo.toml"
            msrv_cache[crate_root] = (
                parse_msrv(toml.read_text(errors="replace")) if toml.exists() else None
            )
        source = rs.read_text(errors="replace")
        adopted += count_inline_const(source)
        sites.extend(audit_source(str(rs), source, msrv_cache[crate_root]))
    return sites, adopted


def _self_check() -> int:
    src = (
        "fn f() { assert!(core::mem::size_of::<u64>() == 8); }\n"
        "const X: () = const { assert!(core::mem::align_of::<u64>() == 8) };\n"
        "fn g() -> [Option<u8>; 4] { [None; 4] }\n"
    )
    sites = audit_source("demo.rs", src, (1, 85, 0))
    kinds = {(s.kind, s.disposition) for s in sites}
    assert ("type-assert", "convert") in kinds
    assert ("array-repeat", "convert") in kinds
    assert count_inline_const(src) == 1
    print("rust_inline_const_audit: ok")
    return 0


if __name__ == "__main__":
    if len(sys.argv) > 1:
        found, adopted = audit_tree(Path(sys.argv[1]))
        convert = sum(1 for s in found if s.disposition == "convert")
        print(
            f"inline-const audit: {len(found)} candidate sites "
            f"({convert} convert, {len(found) - convert} decline), "
            f"{adopted} inline const blocks already present"
        )
        for site in found[:20]:
            print(
                f"  {site.path}:{site.line} {site.kind} "
                f"{site.disposition} -- {site.reason}"
            )
        sys.exit(0)
    sys.exit(_self_check())
