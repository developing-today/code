#!/usr/bin/env python3
"""Workspace #[deprecated] SemVer audit (#27130).

Clippy's ``deprecated_semver`` lint requires every
``#[deprecated(since = "...", note = "...")]`` to carry a version that is
valid SemVer and not in the future relative to the crate version, plus a
migration note.  A bare ``#[deprecated]`` or ``since = "next release"``
tells downstream users nothing about when the item went away or what to use
instead.  This module audits Rust source text for the same rules so the
check can run over a tree without a compiler.
"""

from __future__ import annotations

import re

_ATTR = re.compile(r"#\[\s*deprecated\s*(?:\((?P<args>[^)]*)\))?\s*\]")
_KV = re.compile(r'(\w+)\s*=\s*"([^"]*)"')
_SEMVER = re.compile(
    r"^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)"
    r"(?:-([0-9A-Za-z.-]+))?(?:\+[0-9A-Za-z.-]+)?$"
)


def parse_version(text):
    """Return (major, minor, patch) or None if not valid SemVer core."""
    m = _SEMVER.match(text.strip())
    if not m:
        return None
    return tuple(int(m.group(i)) for i in (1, 2, 3))


def find_deprecated(source):
    """Return list of {since, note, line} for each #[deprecated] in source."""
    out = []
    for m in _ATTR.finditer(source):
        args = dict(_KV.findall(m.group("args") or ""))
        out.append(
            {
                "since": args.get("since"),
                "note": args.get("note"),
                "line": source.count("\n", 0, m.start()) + 1,
            }
        )
    return out


def audit(source, crate_version=None):
    """Return (severity, message) findings for one Rust source file."""
    findings = []
    current = parse_version(crate_version) if crate_version else None
    if crate_version and current is None:
        raise ValueError(f"crate_version {crate_version!r} is not SemVer")
    for item in find_deprecated(source):
        where = f"line {item['line']}"
        since, note = item["since"], item["note"]
        if since is None:
            findings.append(
                ("error", f'{where}: #[deprecated] without since = "x.y.z"')
            )
        else:
            parsed = parse_version(since)
            if parsed is None:
                findings.append(
                    (
                        "error",
                        f"{where}: deprecated since {since!r} is not valid SemVer",
                    )
                )
            elif current is not None and parsed > current:
                findings.append(
                    (
                        "error",
                        f"{where}: deprecated since {since} is after crate "
                        f"version {crate_version} (future deprecation)",
                    )
                )
        if not note or not note.strip():
            findings.append(
                ("warning", f"{where}: #[deprecated] without a migration note")
            )
    return findings


def _self_check():
    good = '#[deprecated(since = "1.2.0", note = "use new_fn")]\npub fn old() {}'
    assert audit(good, "1.3.0") == []
    bad = '#[deprecated]\npub fn a() {}\n#[deprecated(since = "soon")]\npub fn b() {}'
    msgs = [m for _, m in audit(bad, "1.0.0")]
    assert any("without since" in m for m in msgs), msgs
    assert any("not valid SemVer" in m for m in msgs), msgs
    print("deprecated_semver_audit self-check ok")


if __name__ == "__main__":
    _self_check()
