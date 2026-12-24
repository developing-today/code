#!/usr/bin/env python3
"""Cargo virtual-workspace resolver lint (#25569).

A virtual workspace manifest (``[workspace]`` with no ``[package]``)
defaults to feature resolver ``"1"``.  Resolver 1 can unify features
from ``[target.'cfg(...)'.dependencies]`` into builds for platforms
where those dependencies do not apply.  When a virtual workspace
declares target-cfg dependencies, it should therefore pin
``resolver = "2"`` (or ``"3"``) in ``[workspace]`` explicitly instead
of inheriting the legacy default.
"""

from __future__ import annotations

import sys

try:
    import tomllib
except ModuleNotFoundError:  # pragma: no cover - Python < 3.11
    tomllib = None

DEPENDENCY_TABLES = ("dependencies", "dev-dependencies", "build-dependencies")
MODERN_RESOLVERS = {"2", "3"}


def target_cfg_dependency_tables(manifest):
    """Return target-cfg dependency table names declared by a manifest."""
    found = []
    targets = manifest.get("target") if isinstance(manifest, dict) else None
    if not isinstance(targets, dict):
        return found
    for target, tables in targets.items():
        if not (isinstance(target, str) and target.startswith("cfg(")):
            continue
        if not isinstance(tables, dict):
            continue
        for table in DEPENDENCY_TABLES:
            dependencies = tables.get(table)
            if isinstance(dependencies, dict) and dependencies:
                found.append("target.{}.{}".format(target, table))
    return found


def validate_manifest(manifest):
    """Return findings for one parsed Cargo.toml mapping."""
    findings = []
    if not isinstance(manifest, dict):
        return ["Cargo manifest must be a mapping"]
    workspace = manifest.get("workspace")
    if not isinstance(workspace, dict):
        return findings
    if isinstance(manifest.get("package"), dict):
        # Root-package workspaces take their resolver default from the
        # package edition; this lint is specifically for virtual
        # workspaces, whose default stays at resolver 1.
        return findings

    cfg_tables = target_cfg_dependency_tables(manifest)
    resolver = workspace.get("resolver")
    if resolver is not None and resolver not in {"1", "2", "3"}:
        findings.append(
            "workspace.resolver is {!r}; expected \"1\", \"2\", or \"3\"".format(
                resolver
            )
        )
        return findings
    if cfg_tables and resolver not in MODERN_RESOLVERS:
        findings.append(
            "virtual workspace declares {} but workspace.resolver is {}; "
            "set resolver = \"2\" (or \"3\") so target-cfg dependency "
            "features are not unified into non-matching platforms".format(
                ", ".join(cfg_tables),
                repr(resolver) if resolver is not None else "unset (defaults to \"1\")",
            )
        )
    return findings


def validate_toml(text):
    """Parse and validate Cargo.toml text."""
    if tomllib is None:
        return ["tomllib is unavailable; Python 3.11+ is required"]
    return validate_manifest(tomllib.loads(text))


def _self_check():
    bad = {
        "workspace": {"members": ["crates/*"]},
        "target": {"cfg(windows)": {"dependencies": {"winapi": "0.3"}}},
    }
    good = {
        "workspace": {"members": ["crates/*"], "resolver": "2"},
        "target": {"cfg(windows)": {"dependencies": {"winapi": "0.3"}}},
    }
    assert len(validate_manifest(bad)) == 1
    assert validate_manifest(good) == []
    print("ok: Cargo virtual-workspace resolver lint self-check passed")
    return 0


def main(argv):
    paths = [arg for arg in argv[1:] if not arg.startswith("--")]
    if not paths:
        return _self_check()
    if len(paths) != 1:
        print("usage: cargo_virtual_workspace_resolver_lint.py [Cargo.toml]")
        return 2
    with open(paths[0], encoding="utf-8") as handle:
        findings = validate_toml(handle.read())
    for finding in findings:
        print("ERROR: {}".format(finding))
    if not findings:
        print("ok: virtual workspace resolver is explicit where required")
    return 1 if findings else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
