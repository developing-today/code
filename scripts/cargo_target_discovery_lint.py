#!/usr/bin/env python3
"""Cargo target auto-discovery & required-features lint (#26999).

Cargo silently auto-discovers targets: every ``src/bin/*.rs`` becomes a
binary, every ``examples/*.rs`` an example, and so on, unless the manifest
opts out with ``autobins = false`` / ``autoexamples = false`` / ...  A stray
file dropped into ``src/bin/`` therefore becomes a shipped binary nobody
declared, and a multi-binary crate without ``default-run`` makes plain
``cargo run`` ambiguous.  Feature-gated binaries must say so with
``required-features`` or ``cargo build`` tries (and fails) to build them
without the feature.

This module lints one parsed manifest (a dict, e.g. from ``tomllib``) plus
the crate's file listing, and returns (severity, message) findings.
"""

from __future__ import annotations

AUTO_KEYS = {  # manifest key -> directory Cargo scans when it is not false
    "autobins": "src/bin",
    "autoexamples": "examples",
    "autotests": "tests",
    "autobenches": "benches",
}


def _discovered(files, directory):
    """Target names Cargo would auto-discover under ``directory``."""
    names = []
    prefix = directory + "/"
    for path in files:
        if not path.startswith(prefix):
            continue
        rest = path[len(prefix) :]
        if "/" not in rest and rest.endswith(".rs"):
            names.append(rest[:-3])
        elif rest.endswith("/main.rs") and rest.count("/") == 1:
            names.append(rest.split("/")[0])
    return sorted(names)


def lint(manifest, files=()):
    """Lint one Cargo.toml (parsed) against the crate file listing."""
    findings = []
    package = manifest.get("package", {})
    features = manifest.get("features", {})
    bins = manifest.get("bin", [])
    declared = [b.get("name") for b in bins if b.get("name")]

    if len(declared) != len(set(declared)):
        findings.append(("error", "duplicate [[bin]] names declared"))

    # Auto-discovery: files Cargo will turn into targets undeclared.
    discovered_bins = []
    for key, directory in AUTO_KEYS.items():
        if package.get(key) is False:
            continue
        found = _discovered(files, directory)
        if key == "autobins":
            discovered_bins = [n for n in found if n not in declared]
        undeclared = (
            [n for n in found if n not in declared] if key == "autobins" else found
        )
        if undeclared and package.get(key) is not True:
            findings.append(
                (
                    "warning",
                    f"{key} is implicit and {directory}/ yields undeclared "
                    f"targets {undeclared}; declare them or set {key} = false",
                )
            )

    # Multi-binary crates need default-run for unambiguous `cargo run`.
    all_bins = declared + discovered_bins
    default_run = package.get("default-run")
    if len(all_bins) > 1 and not default_run:
        findings.append(
            (
                "error",
                f"multi-binary crate {sorted(all_bins)} has no default-run; "
                "`cargo run` is ambiguous",
            )
        )
    if default_run and all_bins and default_run not in all_bins:
        findings.append(
            (
                "error",
                f"default-run {default_run!r} names no declared/discovered bin "
                f"{sorted(all_bins)}",
            )
        )

    # required-features must name real features; a bin whose name matches a
    # feature but lacks the guard will be built without that feature.
    for b in bins:
        name = b.get("name", "?")
        required = b.get("required-features", [])
        for feat in required:
            if feat not in features:
                findings.append(
                    (
                        "error",
                        f"bin {name!r} required-features names undeclared "
                        f"feature {feat!r}",
                    )
                )
        if name in features and name not in required:
            findings.append(
                (
                    "warning",
                    f"bin {name!r} shares its name with feature {name!r} but "
                    "has no required-features guard; it will build (and likely "
                    "fail) without the feature",
                )
            )
        path = b.get("path")
        if path is not None and not path.endswith(".rs"):
            findings.append(("error", f"bin {name!r} path {path!r} is not a .rs file"))
    return findings


def _self_check():
    ok = {
        "package": {
            "name": "x",
            "autobins": False,
            "autoexamples": False,
            "autotests": False,
            "autobenches": False,
        },
        "features": {"cli": []},
        "bin": [
            {"name": "cli", "path": "src/bin/cli.rs", "required-features": ["cli"]}
        ],
    }
    assert lint(ok, ["src/bin/cli.rs"]) == []
    bad = {
        "package": {"name": "y"},
        "features": {},
        "bin": [{"name": "a"}, {"name": "b"}],
    }
    msgs = [m for _, m in lint(bad, ["src/bin/stray.rs"])]
    assert any("default-run" in m for m in msgs), msgs
    assert any("stray" in m for m in msgs), msgs
    print("cargo_target_discovery_lint self-check ok")


if __name__ == "__main__":
    _self_check()
