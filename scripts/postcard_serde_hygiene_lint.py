#!/usr/bin/env python3
"""Lint core for #25682: postcard/serde default-features hygiene.

Library crates must disable default features on postcard and serde so
no_std consumers are not dragged into std/alloc, and sequence lengths
must be bounded so a varint(usize) written on 64-bit stays readable
(and allocatable) on 32-bit.
"""
from __future__ import annotations

MAX_SEQ = 2**32 - 1
_STD_FEATURES = {"std", "use-std", "alloc", "use-crc"}


def _dep_spec(deps, name):
    """Return (present, default_features_disabled, features, inherited)."""
    if name not in deps:
        return False, False, set(), False
    spec = deps[name]
    if isinstance(spec, str):  # version shorthand keeps defaults
        return True, False, set(), False
    if not isinstance(spec, dict):
        return True, False, set(), False
    inherited = bool(spec.get("workspace"))
    disabled = spec.get("default-features") is False
    return True, disabled, set(spec.get("features") or []), inherited


def evaluate(manifest, is_library=True, sequence_bounds=None,
             no_std=True):
    findings = []
    deps = {}
    for section in ("dependencies", "dev-dependencies",
                    "build-dependencies"):
        deps.update(manifest.get(section) or {})
    for name in ("postcard", "serde"):
        present, disabled, features, inherited = _dep_spec(deps, name)
        if not present:
            continue
        if inherited and not disabled:
            # Workspace inheritance hides the real feature set; unknown
            # is a finding, never a silent pass.
            findings.append({"code": "dep-features-inherited-unknown",
                             "dep": name})
            continue
        if is_library and not disabled:
            findings.append({"code": "dep-default-features-enabled",
                             "dep": name})
        if no_std and is_library:
            bad = sorted(features & _STD_FEATURES)
            if bad:
                findings.append({"code": "dep-std-features-in-no-std",
                                 "dep": name, "features": bad})
    for field, bound in (sequence_bounds or {}).items():
        if bound is None:
            findings.append({"code": "sequence-length-unbounded",
                             "field": field})
        elif not isinstance(bound, int) or bound < 0:
            findings.append({"code": "sequence-bound-invalid",
                             "field": field})
        elif bound > MAX_SEQ:
            findings.append({"code": "sequence-bound-exceeds-u32",
                             "field": field, "bound": bound})
    return findings


def _self_check():
    ok = {"dependencies": {
        "postcard": {"version": "1", "default-features": False},
        "serde": {"version": "1", "default-features": False,
                  "features": ["derive"]}}}
    assert evaluate(ok, sequence_bounds={"items": 4096}) == []
    bad = {"dependencies": {"postcard": "1", "serde": {"version": "1"}}}
    codes = {f["code"] for f in evaluate(bad, sequence_bounds={"x": None})}
    assert codes == {"dep-default-features-enabled",
                     "sequence-length-unbounded"}, codes
    print("postcard_serde_hygiene_lint self-check ok")


if __name__ == "__main__":
    _self_check()
