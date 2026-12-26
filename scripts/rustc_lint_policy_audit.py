#!/usr/bin/env python3
"""rustc CI lint policy hygiene (#27217).

``#![deny(warnings)]`` in library source makes every downstream
build fail on warnings the downstream toolchain introduces; the
deny belongs in CI (``RUSTFLAGS=-D warnings``) where the toolchain
is pinned. For edition/lint migration audits, ``--force-warn``
surfaces a lint as a warning without breaking the build, but only
when it is not paired with ``--cap-lints allow`` (which silences
it) or ``-D warnings`` in the same invocation (which re-denies
it). This module audits source texts and CI flag sets against
that policy.
"""

from __future__ import annotations

import re
import sys

_DENY_WARNINGS = re.compile(r"#\s*!\s*\[\s*deny\s*\([^)]*\bwarnings\b")
_FORBID_WARNINGS = re.compile(r"#\s*!\s*\[\s*forbid\s*\([^)]*\bwarnings\b")


def audit_source(path: str, text: str) -> list[str]:
    findings: list[str] = []
    is_lib = path.endswith(("lib.rs", "/mod.rs")) or "/src/" in path
    if _DENY_WARNINGS.search(text) and is_lib:
        findings.append(
            f"{path}: #![deny(warnings)] in library source; move -D warnings "
            "to CI RUSTFLAGS so downstream toolchains do not break"
        )
    if _FORBID_WARNINGS.search(text):
        findings.append(
            f"{path}: #![forbid(warnings)] cannot be overridden by --force-warn "
            "migration audits; use deny in CI instead"
        )
    return findings


def audit_ci_flags(flags: list[str]) -> list[str]:
    findings: list[str] = []
    joined = " ".join(flags)
    has_deny = "-D warnings" in joined or "-Dwarnings" in joined
    force_warn = [f for f in flags if f.startswith("--force-warn")]
    if not has_deny and not force_warn:
        findings.append("CI flags carry neither -D warnings nor a --force-warn audit")
    if force_warn and has_deny:
        findings.append(
            "--force-warn audit paired with -D warnings re-denies the lint; "
            "run the migration audit as its own non-blocking job"
        )
    if "--cap-lints" in flags:
        idx = flags.index("--cap-lints")
        if idx + 1 < len(flags) and flags[idx + 1] == "allow" and force_warn:
            findings.append("--cap-lints allow silences the --force-warn audit")
    for f in force_warn:
        lint = f.split("=", 1)[1] if "=" in f else ""
        if not lint or lint == "warnings":
            findings.append(
                f"{f}: --force-warn must name a specific lint, not warnings"
            )
    return findings


def audit_workspace(sources: dict[str, str], ci_flags: list[str]) -> list[str]:
    findings: list[str] = []
    for path, text in sorted(sources.items()):
        findings.extend(audit_source(path, text))
    findings.extend(audit_ci_flags(ci_flags))
    return findings


def main() -> int:
    assert (
        audit_workspace({"crates/a/src/lib.rs": "pub fn f() {}"}, ["-D", "warnings"])
        == []
    )
    assert len(audit_source("crates/a/src/lib.rs", "#![deny(warnings)]\n")) == 1
    assert audit_ci_flags(["--force-warn=unused_imports"]) == []
    print("rustc_lint_policy_audit self-check ok")
    return 0


if __name__ == "__main__":
    sys.exit(main())
