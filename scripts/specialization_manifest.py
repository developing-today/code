#!/usr/bin/env python3
"""id.specialization-manifest.v1 declarations and pre-connect (#21464).

Pure-core slice of IDEA-0533/IDEA-0579: machine-verifiable runtime
specialization declarations tagged cosmetic-only, ergonomic-enhanced,
feature-extended, or rules-divergent. A host rejects any requested raw
capability (HTTP headers/cookies, CSS, Kitty graphics, Gemini client
certs, local FS access) that the manifest does not declare, that its tag
is too weak to cover, or that exceeds the host's maximum tag. app.toml /
signed-record wiring is the umbrella's remaining scope.
"""

from __future__ import annotations

SCHEMA = "id.specialization-manifest.v1"
TAGS = ("cosmetic-only", "ergonomic-enhanced", "feature-extended",
        "rules-divergent")

# Minimum tag that may declare each raw capability.
FEATURE_MIN_TAG = {
    "raw_css": "cosmetic-only",
    "kitty_graphics": "ergonomic-enhanced",
    "raw_http_headers": "ergonomic-enhanced",
    "raw_cookies": "feature-extended",
    "gemini_client_certs": "feature-extended",
    "local_fs_access": "rules-divergent",
}
FIELDS = {"schema", "tag", "declared_features", "justification"}


def _tag_index(tag):
    if tag not in TAGS:
        raise ValueError(f"unknown specialization tag: {tag!r}")
    return TAGS.index(tag)


def validate_manifest(manifest):
    """Return a list of validation errors (empty means valid)."""
    if not isinstance(manifest, dict):
        return ["manifest must be a mapping"]
    errors = []
    unknown = sorted(set(manifest) - FIELDS)
    if unknown:
        errors.append(f"unknown fields: {unknown}")
    if manifest.get("schema") != SCHEMA:
        errors.append(f"schema must be {SCHEMA!r}")
    tag = manifest.get("tag")
    if tag not in TAGS:
        errors.append(f"tag must be one of {TAGS}")
        tag = None
    features = manifest.get("declared_features")
    if not isinstance(features, list) or not all(
            isinstance(f, str) for f in features or []):
        errors.append("declared_features must be a list of feature names")
        features = []
    bad = sorted(set(features) - set(FEATURE_MIN_TAG))
    if bad:
        errors.append(f"unknown declared features: {bad}")
    if len(set(features)) != len(features):
        errors.append("declared_features has duplicates")
    if tag is not None:
        for feature in features:
            required = FEATURE_MIN_TAG.get(feature)
            if required and _tag_index(tag) < _tag_index(required):
                errors.append(
                    f"{feature} requires tag {required}, manifest is {tag}")
    if tag == "rules-divergent" and not str(
            manifest.get("justification") or "").strip():
        errors.append("rules-divergent manifests require a justification")
    return errors


def pre_connect(manifest, requested_features, host_max_tag="feature-extended"):
    """Return (allowed, reasons). Undeclared requests are always denied."""
    errors = validate_manifest(manifest)
    if errors:
        return (False, [f"invalid manifest: {e}" for e in errors])
    host_i = _tag_index(host_max_tag)
    reasons = []
    if _tag_index(manifest["tag"]) > host_i:
        reasons.append(
            f"manifest tag {manifest['tag']} exceeds host maximum "
            f"{host_max_tag}")
    declared = set(manifest["declared_features"])
    for feature in requested_features:
        if feature not in FEATURE_MIN_TAG:
            reasons.append(f"unknown requested feature: {feature}")
        elif feature not in declared:
            reasons.append(f"undeclared feature requested: {feature}")
    return (not reasons, reasons)
