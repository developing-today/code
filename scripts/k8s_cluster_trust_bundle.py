#!/usr/bin/env python3
"""ClusterTrustBundle projected-volume migration checks (#27162).

Evaluates whether per-namespace CA ConfigMap projections can migrate to
``certificates.k8s.io/v1`` ClusterTrustBundle projected volumes. Signer-linked
attest permissions (writing/attesting bundles for a signer) must stay separate
from distribution permissions (reading bundles), and consumers must validate
that trust anchors are non-empty PEM before trusting them.
"""

from __future__ import annotations

import re
import sys

API_VERSION = "certificates.k8s.io/v1"
_PEM_BLOCK = re.compile(
    r"-----BEGIN CERTIFICATE-----([A-Za-z0-9+/=\s]+)-----END CERTIFICATE-----"
)
ATTEST_VERBS = frozenset({"attest", "create", "update", "patch", "delete"})
DISTRIBUTION_VERBS = frozenset({"get", "list", "watch"})


def pem_anchor_count(trust_anchors: str) -> int:
    if not trust_anchors or not trust_anchors.strip():
        return 0
    count = 0
    for match in _PEM_BLOCK.finditer(trust_anchors):
        body = "".join(match.group(1).split())
        if body:
            count += 1
    return count


def check_bundle(bundle: dict) -> list[str]:
    findings: list[str] = []
    if bundle.get("apiVersion") != API_VERSION:
        findings.append(f"apiVersion must be {API_VERSION}")
    if bundle.get("kind") != "ClusterTrustBundle":
        findings.append("kind must be ClusterTrustBundle")
    spec = bundle.get("spec") or {}
    if pem_anchor_count(spec.get("trustAnchors", "")) == 0:
        findings.append("spec.trustAnchors must contain non-empty PEM CA(s)")
    signer = spec.get("signerName")
    if signer is not None and "/" not in str(signer):
        findings.append("signerName must be a domain-prefixed signer identifier")
    return findings


def check_projected_volume(volume: dict) -> list[str]:
    findings: list[str] = []
    projected = volume.get("projected") or {}
    sources = projected.get("sources") or []
    bundle_sources = [s for s in sources if "clusterTrustBundle" in s]
    if not bundle_sources:
        return ["projected volume has no clusterTrustBundle source"]
    for source in bundle_sources:
        ref = source["clusterTrustBundle"] or {}
        if not ref.get("name") and not ref.get("signerName"):
            findings.append("clusterTrustBundle source needs name or signerName")
        if not ref.get("path"):
            findings.append("clusterTrustBundle source needs a target path")
    return findings


def check_rbac_separation(bindings: list[dict]) -> list[str]:
    """Attest subjects must not also hold plain distribution-only roles merged
    into the same binding, and vice versa."""
    findings: list[str] = []
    for binding in bindings:
        verbs = set(binding.get("verbs") or [])
        subject = binding.get("subject", "?")
        if verbs & ATTEST_VERBS and verbs & DISTRIBUTION_VERBS:
            findings.append(
                f"{subject}: attest and distribution verbs in one binding; "
                "keep signer-linked attest RBAC separate"
            )
        if "attest" in verbs and not binding.get("signerName"):
            findings.append(f"{subject}: attest verb must be signer-linked")
    return findings


def evaluate_migration(
    bundles: list[dict], volumes: list[dict], bindings: list[dict]
) -> dict:
    blockers: list[str] = []
    for bundle in bundles:
        blockers.extend(check_bundle(bundle))
    for volume in volumes:
        blockers.extend(check_projected_volume(volume))
    blockers.extend(check_rbac_separation(bindings))
    if not bundles:
        blockers.append("no ClusterTrustBundle objects to migrate to")
    return {"migrate": not blockers, "blockers": blockers}


def main(argv: list[str]) -> int:
    print(f"apiVersion={API_VERSION} attest={sorted(ATTEST_VERBS)}")
    print(f"distribution={sorted(DISTRIBUTION_VERBS)}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
