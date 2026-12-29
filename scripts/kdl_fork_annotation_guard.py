#!/usr/bin/env python3
"""Rust KDL fork annotation guard (#5753).

Fork base is kdl-org/kdl-rs (the `kdl` crate), version-pinned,
format-preserving, dual-version (KDL 1.0 + 2.0), with serde and KQL
retained. The fork's extension list is the annotation generalization
(children, property, and universal annotations -- kdl-org/kdl
discussions #344/#362, not adopted into KDL 2.0): annotations must
round-trip losslessly, and divergence from upstream is documented,
never silent.
"""

import sys

ANNOTATIONS = ("children", "property", "universal")


def check(item):
    findings = []
    if item.get("fork_base") != "kdl-org/kdl-rs":
        findings.append("fork base is not kdl-org/kdl-rs")
    if not item.get("version_pinned"):
        findings.append("fork base version not pinned")
    if set(item.get("kdl_versions") or []) != {"1.0", "2.0"}:
        findings.append("not dual-version (KDL 1.0 + 2.0)")
    if not item.get("format_preserving"):
        findings.append("parser not format-preserving")
    for feat in ("serde", "kql"):
        if not item.get(feat):
            findings.append(f"{feat} support dropped")
    for ann in ANNOTATIONS:
        if ann not in (item.get("annotations") or []):
            findings.append(f"missing {ann} annotation support")
    if not item.get("annotation_roundtrip_lossless"):
        findings.append("annotations do not round-trip losslessly")
    if item.get("diverges_from_upstream") and not item.get("divergence_documented"):
        findings.append("upstream divergence undocumented")
    return findings


def _self_check():
    good = {
        "fork_base": "kdl-org/kdl-rs",
        "version_pinned": "6.7.1",
        "kdl_versions": ["1.0", "2.0"],
        "format_preserving": True,
        "serde": True,
        "kql": True,
        "annotations": list(ANNOTATIONS),
        "annotation_roundtrip_lossless": True,
    }
    assert check(good) == [], check(good)
    assert check(dict(good, annotations=["children"])) != []
    assert check(dict(good, kdl_versions=["2.0"])) != []
    print("kdl_fork_annotation_guard self-check ok")


if __name__ == "__main__":
    _self_check()
    sys.exit(0)
