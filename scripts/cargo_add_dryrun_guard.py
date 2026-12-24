#!/usr/bin/env python3
"""Guard for cargo add --dry-run in onboarding/automation workflows (#25879).

Standardizes programmatic Cargo.toml edits: automated `cargo add` runs must
preview with --dry-run first, scope flags (--dev/--build/--target) must be
coherent, -F features must be `feature` or `crate/feature`, --rename must be
a valid Rust identifier, and unknown flags are refused rather than passed
through to mutate a manifest in an unreviewed way.
"""

import re
import shlex
import sys

KNOWN_FLAGS = {
    "--dry-run",
    "--dev",
    "--build",
    "--no-default-features",
    "--offline",
    "--locked",
    "--frozen",
    "--quiet",
    "-q",
    "--verbose",
    "-v",
}
VALUE_FLAGS = {
    "--target",
    "--rename",
    "-p",
    "--package",
    "--path",
    "--git",
    "--branch",
    "--tag",
    "--rev",
    "--registry",
    "--manifest-path",
}
IDENT = re.compile(r"^[A-Za-z_][A-Za-z0-9_]*$")
FEATURE = re.compile(r"^([A-Za-z0-9_-]+/)?[A-Za-z0-9_][A-Za-z0-9_+-]*$")
TARGET = re.compile(r"^[A-Za-z0-9_]+(-[A-Za-z0-9_.]+)+$")


def audit_command(cmd, automated=True):
    findings = []
    try:
        tokens = shlex.split(cmd)
    except ValueError:
        return ["unparseable command line"]
    if tokens[:2] != ["cargo", "add"]:
        return ["not a cargo add command"]
    args = tokens[2:]
    if automated and "--dry-run" not in args:
        findings.append(
            "automated cargo add without --dry-run mutates Cargo.toml unpreviewed"
        )
    if "--dev" in args and "--build" in args:
        findings.append("--dev and --build together are incoherent dependency scopes")
    i = 0
    crates = []
    while i < len(args):
        tok = args[i]
        if tok in ("-F", "--features"):
            if i + 1 >= len(args):
                findings.append(f"{tok} without a feature value")
            else:
                for feat in args[i + 1].split(","):
                    if not FEATURE.match(feat):
                        findings.append(f"malformed feature spec: {feat!r}")
                i += 1
        elif tok.startswith("--features="):
            for feat in tok.split("=", 1)[1].split(","):
                if not FEATURE.match(feat):
                    findings.append(f"malformed feature spec: {feat!r}")
        elif tok in VALUE_FLAGS:
            if i + 1 >= len(args):
                findings.append(f"{tok} without a value")
            else:
                value = args[i + 1]
                if tok == "--rename" and not IDENT.match(value):
                    findings.append(
                        f"--rename {value!r} is not a valid Rust identifier"
                    )
                if tok == "--target" and not TARGET.match(value):
                    findings.append(
                        f"--target {value!r} is not a target triple or cfg expression"
                    )
                i += 1
        elif tok.startswith("--") and tok.split("=", 1)[0] in VALUE_FLAGS:
            flag, value = tok.split("=", 1)
            if flag == "--rename" and not IDENT.match(value):
                findings.append(f"--rename {value!r} is not a valid Rust identifier")
        elif tok.startswith("-") and tok not in KNOWN_FLAGS:
            findings.append(f"unknown cargo add flag: {tok}")
        elif not tok.startswith("-"):
            crates.append(tok)
        i += 1
    if not crates and "--path" not in args and "--git" not in args:
        findings.append("cargo add names no crate, --path, or --git source")
    return findings


def self_check():
    assert (
        audit_command("cargo add serde --dry-run -F derive --no-default-features") == []
    )
    assert audit_command("cargo add tokio -F rt-multi-thread")
    assert audit_command("cargo add x --dry-run --rename 9bad")
    print("cargo_add_dryrun_guard self-check ok")


if __name__ == "__main__":
    if "--self-check" in sys.argv:
        self_check()
    else:
        print(__doc__)
