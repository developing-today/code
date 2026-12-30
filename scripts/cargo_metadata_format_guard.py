#!/usr/bin/env python3
"""cargo metadata --format-version pinning + additive-field guard (#25389).

Automation that shells out to `cargo metadata` without pinning
--format-version 1 is exposed to a future Cargo changing the default
schema under it; automation that deserializes the output with a
strict schema breaks on every additive optional field a newer Cargo
emits. This guard pins both sides: invocations must carry
--format-version 1 (either spelling), and consumers must accept
unknown additive fields while still requiring the fields they read
and refusing a metadata `version` other than 1. Pure stdlib.
"""

from __future__ import annotations

import re

REQUIRED_FIELDS = (
    "packages",
    "workspace_members",
    "target_directory",
    "workspace_root",
)
_INVOCATION = re.compile(r"\bcargo\s+metadata\b([^\n;|&]*)")
_PIN = re.compile(r"--format-version(?:=|\s+)1(?![0-9])")


def audit_invocations(text):
    """Findings for each `cargo metadata` call lacking the pin."""
    findings = []
    for lineno, line in enumerate(text.splitlines(), 1):
        for match in _INVOCATION.finditer(line):
            if not _PIN.search(match.group(1)):
                findings.append(f"line-{lineno}:cargo-metadata-unpinned-format-version")
    return sorted(findings)


def check_metadata(doc):
    """Validate a parsed `cargo metadata --format-version 1` document.

    Unknown top-level fields are additive and ignored by design;
    missing required fields and a non-1 `version` are findings.
    """
    findings = []
    if not isinstance(doc, dict):
        return ["metadata-not-an-object"]
    version = doc.get("version")
    if version is not None and version != 1:
        findings.append(f"metadata-version-not-1:{version}")
    for field in REQUIRED_FIELDS:
        if field not in doc:
            findings.append(f"metadata-missing-field:{field}")
    members = doc.get("workspace_members")
    packages = doc.get("packages")
    if isinstance(members, list) and isinstance(packages, list):
        known = {p.get("id") for p in packages if isinstance(p, dict)}
        for member in members:
            if member not in known:
                findings.append(f"workspace-member-not-in-packages:{member}")
    return sorted(findings)


def _self_check():
    assert audit_invocations("cargo metadata --format-version 1") == []
    assert audit_invocations("cargo metadata --no-deps") != []
    doc = {
        "version": 1,
        "packages": [{"id": "a 0.1.0"}],
        "workspace_members": ["a 0.1.0"],
        "target_directory": "/t",
        "workspace_root": "/w",
        "future_additive_field": {"x": 1},
    }
    assert check_metadata(doc) == []
    print("cargo_metadata_format_guard self-check ok")


if __name__ == "__main__":
    _self_check()
