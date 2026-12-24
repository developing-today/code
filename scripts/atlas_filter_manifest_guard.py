#!/usr/bin/env python3
"""Atlas schema-driven filter manifest guard (#6228).

Invariants from the #5410 design: sensitivity/ceiling semantics stay
code-defined (no sensitivity keys in the manifest schema), shapes and
stores are code-defined, `exact` means decoded element equality
(JSON-encode then LIKE-escape), the built-in manifest must reproduce
today's surface byte-identically (parity fixtures), serve-mode
CacheKey carries (manifest_version, content_hash), and the manifest
writer commits in the same transaction as the labels.
"""
import sys

FORBIDDEN_KEYS = {"sensitivity", "ceiling", "shape", "store"}


def check(manifest):
    findings = []
    dims = manifest.get("dimensions") or []
    if not dims:
        findings.append("manifest declares no dimensions")
    for d in dims:
        bad = FORBIDDEN_KEYS & set(d)
        if bad:
            findings.append(
                f"dimension {d.get('name')}: code-defined keys in "
                f"manifest: {sorted(bad)}")
        if d.get("kind") == "generic_list" and not d.get("exact_semantics"):
            findings.append(
                f"dimension {d.get('name')}: generic_list without "
                "exact (decoded-equality) semantics")
    if manifest.get("parity_fixtures_identical") is not True:
        findings.append("built-in manifest parity fixtures not identical")
    if not manifest.get("cache_key_fields") or set(
            manifest["cache_key_fields"]) < {"manifest_version",
                                              "content_hash"}:
        findings.append("CacheKey missing manifest_version/content_hash")
    if manifest.get("writer_same_transaction") is not True:
        findings.append("manifest writer not in the labels transaction")
    if manifest.get("serve_validates_surface") is not True:
        findings.append("serve mode does not validate effective surface")
    return findings


def _self_check():
    good = {"dimensions": [{"name": "source-app", "kind": "generic_list",
                            "exact_semantics": True}],
            "parity_fixtures_identical": True,
            "cache_key_fields": ["manifest_version", "content_hash"],
            "writer_same_transaction": True,
            "serve_validates_surface": True}
    assert check(good) == [], check(good)
    bad = dict(good, dimensions=[{"name": "x", "sensitivity": "high"}])
    assert check(bad) != []
    print("atlas_filter_manifest_guard self-check ok")


if __name__ == "__main__":
    _self_check()
    sys.exit(0)
