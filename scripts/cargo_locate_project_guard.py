#!/usr/bin/env python3
"""Cargo workspace-root detection guard (#25923).

Helper scripts must find the workspace root with
`cargo locate-project --workspace --message-format plain`, not ad-hoc
parent-directory loops: a loop stops at the first Cargo.toml (a nested
member, not the workspace root) and mishandles package.workspace
inheritance, so builds silently run against the wrong manifest.
"""

import re
import sys

LOCATE_RE = re.compile(r"cargo\s+locate-project\b([^\n;|&)]*)")
PARENT_LOOP_RE = re.compile(
    r"while\b[^\n]*(?:Cargo\.toml|dirname|\.\.)|"
    r"until\b[^\n]*Cargo\.toml|"
    r"\bcd\s+\.\.(?:\s|;|$)"
)
HARDCODED_ROOT_RE = re.compile(r"(?:\.\./){2,}Cargo\.toml")


def audit_source(text):
    """Findings for one helper-script source text."""
    findings = []
    if not isinstance(text, str) or not text.strip():
        return ["source: empty script, workspace-root detection unverified"]
    for lineno, line in enumerate(text.splitlines(), 1):
        if PARENT_LOOP_RE.search(line):
            findings.append(
                f"line {lineno}: ad-hoc parent-directory walk for the "
                "workspace root; use cargo locate-project --workspace "
                "--message-format plain"
            )
        if HARDCODED_ROOT_RE.search(line):
            findings.append(
                f"line {lineno}: hardcoded relative Cargo.toml path "
                "assumes a fixed nesting depth; use cargo locate-project"
            )
    for match in LOCATE_RE.finditer(text):
        args = match.group(1)
        if "--workspace" not in args:
            findings.append(
                "cargo locate-project without --workspace stops at the "
                "nearest member manifest, not the workspace root"
            )
        if "--message-format" in args and "plain" not in args:
            findings.append(
                "cargo locate-project --message-format without plain "
                "needs a JSON parser; plain prints the path directly"
            )
        elif "--message-format" not in args:
            findings.append(
                "cargo locate-project without --message-format plain "
                "emits JSON the caller must parse"
            )
    return findings


def _self_check():
    good = "root=$(cargo locate-project --workspace --message-format plain)\n"
    assert audit_source(good) == [], audit_source(good)
    bad = "while [ ! -f Cargo.toml ]; do cd ..; done\n"
    assert len(audit_source(bad)) >= 1
    assert len(audit_source("cargo locate-project\n")) == 2
    print("cargo_locate_project_guard self-check OK")
    return 0


if __name__ == "__main__":
    sys.exit(_self_check())
