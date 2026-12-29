#!/usr/bin/env python3
"""Guard for id-explorer deploy gating (code#30740).

A deploy must only ship the artifact the score verifier actually
passed, with a recorded rollback target. Deploying on a red or
skipped verifier, or a digest that was never verified, is named.
"""

from __future__ import annotations


def evaluate(deploy: dict) -> list[str]:
    findings: list[str] = []
    verifier = deploy.get("verifier") or {}
    if verifier.get("conclusion") != "success":
        findings.append("deploy-without-verifier-success")
    if not deploy.get("artifact_digest"):
        findings.append("deploy-without-artifact-digest")
    elif verifier.get("verified_digest") != deploy.get("artifact_digest"):
        findings.append("deployed-digest-not-verified-digest")
    if not deploy.get("rollback_target"):
        findings.append("deploy-without-rollback-target")
    if deploy.get("rollback_target") and deploy["rollback_target"] == deploy.get(
        "artifact_digest"
    ):
        findings.append("rollback-target-is-deployed-artifact")
    if not deploy.get("source_sha"):
        findings.append("deploy-without-source-sha")
    if deploy.get("verifier_skipped"):
        findings.append("verifier-skipped-for-deploy")
    return findings


def _self_check() -> None:
    ok = {
        "verifier": {"conclusion": "success", "verified_digest": "d1"},
        "artifact_digest": "d1",
        "rollback_target": "d0",
        "source_sha": "abc",
    }
    assert evaluate(ok) == []
    assert "deploy-without-verifier-success" in evaluate({})


if __name__ == "__main__":
    _self_check()
    print("id_explorer_deploy_gate_guard self-check ok")
