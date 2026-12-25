#!/usr/bin/env python3
"""Cargo dependency-hygiene guard: duplicate-version report gate (#25835).

The CI check is ``cargo tree --workspace --target all -e no-dev
--duplicates``: every crate that resolves to more than one version in
the shipped (non-dev) graph, across all targets, is a finding unless
allowlisted with a reason and an expiry.  This module parses that
report, judges it against the allowlist, and validates that the CI
command itself keeps the flags that make the report meaningful
(dropping ``--target all`` or ``-e no-dev`` silently shrinks the
graph being audited).  It also pins the documented feature-tracing
command, ``cargo tree -e features -i <crate>``, for tracing
unintended feature unification.
"""

from __future__ import annotations

import re
import sys
from datetime import date

REQUIRED_FLAGS = ("--workspace", "--target", "all", "-e", "no-dev", "--duplicates")
_HEAD = re.compile(r"^([A-Za-z0-9_-]+) v(\d+\.\d+\.\d+(?:[-+][0-9A-Za-z.-]+)?)\b")


def parse_duplicates(report: str) -> dict[str, list[str]]:
    """Map crate name -> sorted distinct versions from a duplicates report.

    Only unindented ``name vX.Y.Z`` block heads count; tree branches
    (``├──``/``└──``) repeat dependents and must not be read as
    additional resolved versions.
    """
    versions: dict[str, set[str]] = {}
    for line in report.splitlines():
        match = _HEAD.match(line)
        if match:
            versions.setdefault(match.group(1), set()).add(match.group(2))
    return {name: sorted(v) for name, v in sorted(versions.items())}


def audit_duplicates(
    report: str,
    allowlist: dict[str, dict] | None = None,
    today: date | None = None,
) -> list[str]:
    """Findings for crates resolving to >1 version without a live allowance.

    An allowlist entry needs a non-empty ``reason`` and an ISO
    ``expires`` date in the future; an expired or unexplained entry
    is itself a finding, never a silent pass.
    """
    allowlist = allowlist or {}
    today = today or date.today()
    findings: list[str] = []
    for name, versions in parse_duplicates(report).items():
        if len(versions) < 2:
            continue
        entry = allowlist.get(name)
        if entry is None:
            findings.append(
                f"{name} resolves to {len(versions)} versions "
                f"({', '.join(versions)}) with no allowlist entry"
            )
            continue
        if not str(entry.get("reason", "")).strip():
            findings.append(f"{name} allowlist entry has no reason")
            continue
        try:
            expires = date.fromisoformat(str(entry.get("expires", "")))
        except ValueError:
            findings.append(f"{name} allowlist entry has no valid expires date")
            continue
        if expires < today:
            findings.append(
                f"{name} allowlist entry expired {expires.isoformat()} "
                f"but duplicates remain ({', '.join(versions)})"
            )
    return findings


def validate_ci_command(command: str) -> list[str]:
    """The hygiene command must keep every flag that widens the audit."""
    tokens = command.split()
    findings: list[str] = []
    if tokens[:2] != ["cargo", "tree"]:
        findings.append("command must start with 'cargo tree'")
    for flag in ("--workspace", "--duplicates"):
        if flag not in tokens:
            findings.append(f"missing {flag}")
    if "--target" not in tokens or tokens[tokens.index("--target") + 1 :][:1] != [
        "all"
    ]:
        findings.append(
            "missing '--target all' (host-only graph hides target-specific duplicates)"
        )
    if "-e" not in tokens or tokens[tokens.index("-e") + 1 :][:1] != ["no-dev"]:
        findings.append(
            "missing '-e no-dev' (dev edges drown shipped duplicates in noise)"
        )
    if "--offline" in tokens:
        findings.append(
            "--offline can report a stale lockfile graph; resolve fresh in CI"
        )
    return findings


def feature_trace_command(crate: str) -> str:
    """Documented command for tracing unintended feature unification."""
    if not re.fullmatch(r"[A-Za-z0-9_-]+", crate):
        raise ValueError(f"invalid crate name {crate!r}")
    return f"cargo tree -e features -i {crate}"


def _self_check() -> int:
    report = "syn v1.0.109\n├── a\nsyn v2.0.60\n└── b\nserde v1.0.219\n"
    assert parse_duplicates(report) == {
        "serde": ["1.0.219"],
        "syn": ["1.0.109", "2.0.60"],
    }
    assert len(audit_duplicates(report)) == 1
    assert (
        audit_duplicates(
            report,
            {"syn": {"reason": "proc-macro pin", "expires": "2999-01-01"}},
        )
        == []
    )
    assert (
        validate_ci_command(
            "cargo tree --workspace --target all -e no-dev --duplicates"
        )
        == []
    )
    assert feature_trace_command("syn") == "cargo tree -e features -i syn"
    print("cargo_tree_duplicates_guard self-check ok")
    return 0


if __name__ == "__main__":
    sys.exit(_self_check())
