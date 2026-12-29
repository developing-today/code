#!/usr/bin/env python3
"""Cargo Package ID specifier guard (#25932).

Release/CI tooling must resolve packages with `cargo pkgid` /
`cargo metadata` Package ID specifiers instead of ad-hoc Cargo.toml
string parsing, so multi-version dependencies resolve unambiguously.
A bare package name is not a specifier: when two versions of a crate
are in the graph it silently picks (or errors on) the wrong one.
"""

import re
import sys

SEMVER_RE = re.compile(r"^\d+\.\d+\.\d+(?:[-+][0-9A-Za-z.-]+)?$")
NAME_RE = re.compile(r"^[A-Za-z0-9_-]+$")
ADHOC_RE = re.compile(r"\b(?:grep|sed|awk|cut)\b[^\n]*Cargo\.toml")
PKGID_RE = re.compile(r"cargo\s+pkgid\b([^\n;|&]*)")


def check_specifier(spec):
    """Findings for one Package ID specifier string."""
    findings = []
    if not isinstance(spec, str) or not spec.strip():
        return ["specifier: empty Package ID specifier"]
    spec = spec.strip()
    if "#" in spec:
        url, _, frag = spec.rpartition("#")
        if not url:
            findings.append(f"{spec}: '#' fragment without a source URL")
        spec = frag
        if not spec:
            findings.append("specifier: empty fragment after '#'")
            return findings
    if "@" in spec:
        name, _, version = spec.partition("@")
        if not NAME_RE.match(name):
            findings.append(f"{spec}: invalid package name {name!r}")
        if not SEMVER_RE.match(version):
            findings.append(f"{spec}: version {version!r} is not a full semver pin")
    elif ":" in spec:
        name, _, version = spec.partition(":")
        if not NAME_RE.match(name):
            findings.append(f"{spec}: invalid package name {name!r}")
        findings.append(
            f"{spec}: partial-version specifier is ambiguous across "
            "multi-version graphs; pin name@x.y.z"
        )
        if version and not re.match(r"^\d+(?:\.\d+)?$", version):
            findings.append(f"{spec}: malformed partial version {version!r}")
    else:
        findings.append(
            f"{spec}: bare package name is not a Package ID specifier; "
            "pin name@x.y.z so multi-version deps resolve unambiguously"
        )
    return findings


def audit_source(text):
    """Findings for one helper-script source text."""
    findings = []
    if not isinstance(text, str) or not text.strip():
        return ["source: empty script, pkgid usage unverified"]
    for lineno, line in enumerate(text.splitlines(), 1):
        if ADHOC_RE.search(line):
            findings.append(
                f"line {lineno}: ad-hoc Cargo.toml string parsing; "
                "use cargo pkgid / cargo metadata Package ID specifiers"
            )
    for match in PKGID_RE.finditer(text):
        args = match.group(1).split()
        specs = [a.strip("'\"") for a in args if not a.startswith("-")]
        if not specs:
            findings.append(
                "cargo pkgid without a specifier resolves the current "
                "package only; name the package explicitly"
            )
        for spec in specs:
            if "$" in spec or "{" in spec:
                continue  # interpolated; cannot judge statically
            findings.extend(check_specifier(spec))
    return findings


def _self_check():
    assert check_specifier("serde@1.0.219") == []
    assert (
        check_specifier(
            "registry+https://github.com/rust-lang/crates.io-index#serde@1.0.219"
        )
        == []
    )
    assert len(check_specifier("serde")) == 1
    assert audit_source("cargo pkgid serde@1.0.219\n") == []
    assert len(audit_source("grep '^version' Cargo.toml\n")) == 1
    print("cargo_pkgid_specifier_guard self-check OK")
    return 0


if __name__ == "__main__":
    sys.exit(_self_check())
