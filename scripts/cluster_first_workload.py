#!/usr/bin/env python3
"""First-workload (ID app via FluxCD) readiness gate (#1092).

Pure offline validation: the app is deployed by FluxCD from committed
config only, environment config fully in git, platform dependencies
healthy, image pinned by digest, secrets never plaintext in git, and a
redeploy-from-scratch proof recorded in order. Live deploy stays with
the umbrella.
"""

import re
import sys

DIGEST = re.compile(r"@sha256:[0-9a-f]{64}\Z")
REQUIRED_DEPS = ("postgres", "object-storage")
SCRATCH_STEPS = ("wipe", "bootstrap", "sync", "verify")


def validate_plan(plan):
    """Return findings; empty means the first-workload plan satisfies #1092."""
    findings = []
    if not isinstance(plan, dict):
        return ["plan must be a mapping"]
    if plan.get("deployer") != "fluxcd":
        findings.append("first workload must deploy via FluxCD")
    if plan.get("config_in_git") is not True:
        findings.append("environment config must be fully in git")
    if plan.get("hand_built_state"):
        findings.append("hand-built state banned: bootstrappable from config only")
    image = plan.get("image") or ""
    if not isinstance(image, str) or not DIGEST.search(image):
        findings.append("image must be pinned by sha256 digest, not a tag")
    deps = plan.get("dependencies") or {}
    for dep in REQUIRED_DEPS:
        if deps.get(dep) != "healthy":
            findings.append(f"platform dependency not healthy: {dep}")
    secrets = plan.get("secrets") or {}
    if secrets.get("plaintext_in_git"):
        findings.append("plaintext secrets in git are refused")
    if secrets.get("mechanism") not in ("sealed", "external"):
        findings.append("secrets mechanism must be sealed or external")
    proof = plan.get("scratch_redeploy") or []
    if list(proof) != list(SCRATCH_STEPS):
        findings.append(
            "scratch redeploy proof must record wipe/bootstrap/sync/verify in order"
        )
    if plan.get("runbook_filed") is not True:
        findings.append("runbook notes must be filed")
    return findings


def demo_plan():
    return {
        "deployer": "fluxcd",
        "config_in_git": True,
        "hand_built_state": False,
        "image": "registry.example/id-app@sha256:" + "a" * 64,
        "dependencies": {"postgres": "healthy", "object-storage": "healthy"},
        "secrets": {"mechanism": "sealed", "plaintext_in_git": False},
        "scratch_redeploy": list(SCRATCH_STEPS),
        "runbook_filed": True,
    }


def main(argv):
    if argv == ["--self-check"]:
        assert validate_plan(demo_plan()) == []
        print("cluster_first_workload self-check ok")
        return 0
    print(__doc__)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
