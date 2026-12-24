#!/usr/bin/env python3
"""Guard for cargo remove dependency pruning workflows (#25888).

A pruning plan is an ordered list of commands. The standard: preview every
removal with `cargo remove --dry-run` (scoped with -p in a workspace and
--dev/--build/--target where the dependency lives), apply the identical
command without --dry-run, then verify lockfile consistency with a --locked
command before the change can land.
"""

import shlex
import sys


def _tokens(cmd):
    try:
        return shlex.split(cmd)
    except ValueError:
        return []


def _is(tokens, verb):
    return tokens[:2] == ["cargo", verb]


def audit_plan(commands, workspace=True):
    findings = []
    parsed = [_tokens(c) for c in commands]
    previews = []  # normalized remove commands seen with --dry-run
    applied = False
    verified_after_apply = False
    for tokens in parsed:
        if _is(tokens, "remove"):
            args = tokens[2:]
            crates = []
            skip_next = False
            for a in args:
                if skip_next:
                    skip_next = False
                elif a in ("-p", "--package", "--target", "--manifest-path"):
                    skip_next = True
                elif not a.startswith("-"):
                    crates.append(a)
            if not crates:
                findings.append("cargo remove names no dependency")
            if workspace and "-p" not in args and "--package" not in args:
                findings.append(
                    "workspace cargo remove without -p <pkg> scope is ambiguous"
                )
            if "--dev" in args and "--build" in args:
                findings.append(
                    "--dev and --build together are incoherent dependency scopes"
                )
            normalized = tuple(a for a in args if a != "--dry-run")
            if "--dry-run" in args:
                previews.append(normalized)
            else:
                applied = True
                if normalized not in previews:
                    findings.append(
                        "cargo remove applied without an identical --dry-run preview first"
                    )
        elif applied and tokens[:1] == ["cargo"] and "--locked" in tokens:
            verified_after_apply = True
    if applied and not verified_after_apply:
        findings.append("no --locked verification command runs after the removal")
    if previews and not applied:
        findings.append(
            "dry-run preview recorded but removal never applied or abandoned explicitly"
        )
    return findings


def self_check():
    good = [
        "cargo remove -p app unused-dep --dev --dry-run",
        "cargo remove -p app unused-dep --dev",
        "cargo metadata --locked --format-version 1",
    ]
    assert audit_plan(good) == [], audit_plan(good)
    assert audit_plan(["cargo remove unused-dep"])
    print("cargo_remove_prune_guard self-check ok")


if __name__ == "__main__":
    if "--self-check" in sys.argv:
        self_check()
    else:
        print(__doc__)
