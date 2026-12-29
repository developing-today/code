#!/usr/bin/env python3
"""Crate-root #![deny(warnings)] vs CI RUSTFLAGS audit (#25670).

In-source #![deny(warnings)] in a library crate turns every future
rustc/clippy lint into a breaking change for downstream builders,
and it cannot be relaxed from outside.  Warning-as-error belongs
in CI (-D warnings via RUSTFLAGS or [lints] with workspace
inheritance), where --force-warn can cap lints for a non-blocking
audit run without editing source.
"""

from __future__ import annotations

import re

_DENY = re.compile(r"#\s*!\s*\[\s*deny\s*\(([^)]*)\)\s*\]")
_WARN = re.compile(r"#\s*!\s*\[\s*warn\s*\(([^)]*)\)\s*\]")


class DenyWarningsError(ValueError):
    pass


def crate_root_attrs(source):
    """{'deny': [...], 'warn': [...]} inner attributes at crate root."""
    if not isinstance(source, str):
        raise DenyWarningsError("source text required")
    head = source[:4000]
    deny = [a.strip() for m in _DENY.finditer(head) for a in m.group(1).split(",")]
    warn = [a.strip() for m in _WARN.finditer(head) for a in m.group(1).split(",")]
    return {"deny": deny, "warn": warn}


def audit_crate(name, source, library=True):
    findings = []
    attrs = crate_root_attrs(source)
    if "warnings" in attrs["deny"]:
        if library:
            findings.append(
                f"{name}: #![deny(warnings)] in a library crate root; "
                "move warning-as-error to CI RUSTFLAGS/[lints] so "
                "downstream builders are not broken by new lints"
            )
        else:
            findings.append(
                f"{name}: #![deny(warnings)] in a binary crate root; "
                "prefer CI -D warnings for a relaxable gate"
            )
    if "warnings" in attrs["warn"]:
        findings.append(
            f"{name}: #![warn(warnings)] is redundant; warnings is "
            "not a lint group to warn on"
        )
    return findings


def audit_ci(command):
    """Findings for a CI lint command line."""
    if not isinstance(command, str) or not command.strip():
        raise DenyWarningsError("CI command required")
    findings = []
    if "-D warnings" in command and "--force-warn" in command:
        findings.append(
            "CI command mixes -D warnings with --force-warn; the "
            "force-warn cap silently defeats the gate"
        )
    if "--cap-lints" in command and "allow" in command:
        findings.append(
            "--cap-lints allow in CI hides every lint; reserve it "
            "for dependency builds, not workspace crates"
        )
    return findings


def force_warn_audit_command(crate):
    """Non-blocking capped-lint audit command for one crate."""
    if not crate or not re.fullmatch(r"[\w-]+", crate):
        raise DenyWarningsError(f"bad crate name {crate!r}")
    return (
        f"RUSTFLAGS='--force-warn warnings' cargo check "
        f"-p {crate} --all-targets  # audit only, never a gate"
    )


def _self_check():
    assert audit_crate("x", "#![deny(unsafe_code)]\n") == []
    assert audit_ci("cargo clippy -- -D warnings") == []
    assert "force-warn" in force_warn_audit_command("my-crate")
    print("rust_deny_warnings_audit self-check ok")


if __name__ == "__main__":
    _self_check()
