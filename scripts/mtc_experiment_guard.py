#!/usr/bin/env python3
"""Merkle Tree Certificates experiment guard (code#9167).

MTC is an optional, nonblocking, controlled-stack experiment: never a
v1 dependency, ML-DSA-44 stays the CA baseline, prototype only where
we control issuers and verifier rollout, no production CA/vault/
rotation. Sizes: ML-DSA-44 pk 1312 B, sig 2420 B; a 736 B inclusion
proof is not a whole certificate; standalone fallback carries
checkpoint signatures; leaf key + handshake signature remain.
"""

from __future__ import annotations

MLDSA44_PK, MLDSA44_SIG = 1312, 2420


def audit_experiment(exp: dict) -> list[str]:
    findings = []
    if exp.get("v1_dependency"):
        findings.append("MTC is never a v1 dependency; ML-DSA-44 is the CA baseline")
    if exp.get("ca_baseline") not in (None, "ML-DSA-44"):
        findings.append("keep ML-DSA-44 as the CA baseline")
    if not (exp.get("controls_issuers") and exp.get("controls_verifier_rollout")):
        findings.append("prototype only where we control issuers and verifier rollout")
    if exp.get("production_ca") or exp.get("vault_writes") or exp.get("rotations"):
        findings.append(
            "design/synthetic only: no production CA, vault writes, or rotations"
        )
    if exp.get("claims_removes_leaf_key") or exp.get("claims_removes_handshake_sig"):
        findings.append(
            "MTC removes neither the leaf key nor the TLS handshake signature"
        )
    if not exp.get("standalone_fallback"):
        findings.append("standalone fallback (with checkpoint signatures) must exist")
    if not exp.get("fresh_landmarks_required"):
        findings.append("inclusion proofs need fresh authenticated landmarks")
    return findings


def audit_size_claim(claim: dict) -> list[str]:
    findings = []
    if claim.get("proof_bytes") is not None and claim.get(
        "presented_as_certificate_bytes"
    ):
        findings.append("an inclusion proof (e.g. 736 B) is not a whole certificate")
    if claim.get("comparison") == "classical" and claim.get("claimed_vs_mldsa44"):
        findings.append(
            "the 9% median figure was vs classical chains, not a short ML-DSA-44 chain"
        )
    if claim.get("draft_as_rfc"):
        findings.append("draft-ietf-plants-merkle-tree-certs is not a final RFC")
    return findings


def _self_check() -> None:
    ok = {
        "controls_issuers": True,
        "controls_verifier_rollout": True,
        "standalone_fallback": True,
        "fresh_landmarks_required": True,
    }
    assert audit_experiment(ok) == []
    assert audit_experiment({**ok, "v1_dependency": True})
    assert audit_size_claim(
        {"proof_bytes": 736, "presented_as_certificate_bytes": True}
    )
    print("mtc_experiment_guard self-check OK")


if __name__ == "__main__":
    _self_check()
