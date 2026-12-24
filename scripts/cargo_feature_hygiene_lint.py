#!/usr/bin/env python3
"""Cargo SemVer / dep: feature-hygiene lint (#27059).

An optional dependency named bare in ``[features]`` silently creates an
implicit feature of the same name, coupling the public feature surface to
dependency names; ``dep:`` syntax opts out of that.  Conversely ``dep:``
pointing at a dependency that is not optional (or not declared) is a
manifest error Cargo only reports at build time.  On the API side,
extensible public enums/structs need ``#[non_exhaustive]`` so adding a
variant/field is not a breaking change, and internal traits that must not
be implemented downstream need a sealed supertrait.

This module lints one parsed manifest plus, optionally, Rust source text.
"""

from __future__ import annotations

import re


def _optional_deps(manifest):
    optional, declared = set(), set()
    for section in ("dependencies", "dev-dependencies", "build-dependencies"):
        for name, spec in manifest.get(section, {}).items():
            declared.add(name)
            if isinstance(spec, dict) and spec.get("optional"):
                optional.add(name)
    return declared, optional


def lint_manifest(manifest):
    """Return (severity, message) findings for [features] hygiene."""
    findings = []
    declared, optional = _optional_deps(manifest)
    for feature, entries in manifest.get("features", {}).items():
        for entry in entries:
            if entry.startswith("dep:"):
                dep = entry[4:]
                if dep not in declared:
                    findings.append(
                        (
                            "error",
                            f"feature {feature!r} uses dep:{dep} but {dep!r} is "
                            "not a declared dependency",
                        )
                    )
                elif dep not in optional:
                    findings.append(
                        (
                            "error",
                            f"feature {feature!r} uses dep:{dep} but {dep!r} is "
                            "not optional; dep: only applies to optional deps",
                        )
                    )
            elif "/" in entry:
                dep = entry.split("/", 1)[0].removesuffix("?")
                if dep not in declared:
                    findings.append(
                        (
                            "error",
                            f"feature {feature!r} enables {entry!r} but {dep!r} "
                            "is not a declared dependency",
                        )
                    )
            elif entry in optional:
                findings.append(
                    (
                        "warning",
                        f"feature {feature!r} names optional dependency "
                        f"{entry!r} bare, creating an implicit feature; use "
                        f"dep:{entry} to keep the feature surface explicit",
                    )
                )
    return findings


_PUB_ENUM = re.compile(r"(?P<attrs>(?:#\[[^\]]*\]\s*)*)pub\s+enum\s+(\w+)")
_PUB_TRAIT = re.compile(r"pub\s+trait\s+(\w+)(?:\s*:\s*([^{]+))?\s*\{")


def lint_source(source, extensible=(), sealed=()):
    """Check #[non_exhaustive] on named public enums and sealed traits."""
    findings = []
    for m in _PUB_ENUM.finditer(source):
        if m.group(2) in extensible and "non_exhaustive" not in m.group("attrs"):
            findings.append(
                (
                    "warning",
                    f"pub enum {m.group(2)} is extensible but lacks "
                    "#[non_exhaustive]; adding a variant would be breaking",
                )
            )
    for m in _PUB_TRAIT.finditer(source):
        if m.group(1) in sealed:
            bounds = m.group(2) or ""
            if "Sealed" not in bounds:
                findings.append(
                    (
                        "warning",
                        f"pub trait {m.group(1)} should be sealed but has no "
                        "Sealed supertrait bound",
                    )
                )
    return findings


def _self_check():
    bad = {
        "dependencies": {"serde": {"optional": True}},
        "features": {"json": ["serde"]},
    }
    assert any("dep:serde" in m for _, m in lint_manifest(bad))
    good = {
        "dependencies": {"serde": {"optional": True}},
        "features": {"json": ["dep:serde"]},
    }
    assert lint_manifest(good) == []
    src = "pub enum Kind { A }\n#[non_exhaustive]\npub enum Mode { B }"
    msgs = [m for _, m in lint_source(src, extensible=("Kind", "Mode"))]
    assert len(msgs) == 1 and "Kind" in msgs[0], msgs
    print("cargo_feature_hygiene_lint self-check ok")


if __name__ == "__main__":
    _self_check()
