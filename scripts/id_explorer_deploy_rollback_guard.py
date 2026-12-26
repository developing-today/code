#!/usr/bin/env python3
"""id-explorer deploy rollback-readiness guard (#30740).

A deploy is only rollback-ready when the previous artifact is retained
and was itself verified, the rollback target is exactly that previous
deploy, a post-deploy health check actually ran, and a failed health
check leads to a rollback or a named incident -- never to silence.
"""

from __future__ import annotations

import sys


def validate_deploy(rec: dict) -> list[str]:
    errors: list[str] = []
    deploy_sha = rec.get("deploy_sha") or ""
    previous_sha = rec.get("previous_sha") or ""
    if not deploy_sha:
        errors.append("deploy_sha is required")
    if not previous_sha:
        errors.append("previous_sha is required for rollback")
    if deploy_sha and previous_sha and deploy_sha == previous_sha:
        errors.append("deploy_sha equals previous_sha: no-op deploy")

    if not rec.get("previous_artifact_retained"):
        errors.append("previous artifact not retained: rollback impossible")
    if previous_sha and not rec.get("previous_verified"):
        errors.append("rollback target was never verified green")

    target = rec.get("rollback_target_sha") or ""
    if not target:
        errors.append("rollback_target_sha is required")
    elif previous_sha and target != previous_sha:
        errors.append("rollback target is not the previous deploy")

    health = rec.get("health_check") or {}
    status = health.get("status")
    if status not in ("pass", "fail"):
        errors.append("post-deploy health check missing or unknown")
    elif not health.get("checked_after_deploy"):
        errors.append("health check did not run after the deploy")
    if status == "fail" and not (
        rec.get("rollback_executed") or rec.get("incident_tracked")
    ):
        errors.append("failed health check with neither rollback nor incident")

    if rec.get("automatic_rollback") and not rec.get("rollback_trigger"):
        errors.append("automatic rollback without a named trigger")
    if not rec.get("automatic_rollback") and not rec.get("rollback_owner"):
        errors.append("manual rollback without a named owner")
    return errors


def main() -> int:
    good = {
        "deploy_sha": "abc123",
        "previous_sha": "def456",
        "previous_artifact_retained": True,
        "previous_verified": True,
        "rollback_target_sha": "def456",
        "health_check": {"status": "pass", "checked_after_deploy": True},
        "automatic_rollback": True,
        "rollback_trigger": "health-check-fail",
    }
    errs = validate_deploy(good)
    print("id_explorer_deploy_rollback_guard self-check:", errs or "ok")
    return 1 if errs else 0


if __name__ == "__main__":
    sys.exit(main())
