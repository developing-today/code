#!/usr/bin/env python3
"""Guard for T3 session-proxy provisioning in dispatched jobs (#17171).

The proxy credential is provisioned by name inside the job (Actions secret
-> env -> in-job materialization); its value must never appear in dispatch
args, run metadata, or logs (#16161 constraint).
"""

from __future__ import annotations

SECRET_NAME = "FLEET_T3_SESSION_PROXY"


def check_plan(plan: dict) -> list[str]:
    findings: list[str] = []
    if plan.get("secret_name") != SECRET_NAME:
        findings.append(f"secret must be provisioned by name {SECRET_NAME}")
    for surface in ("dispatch_args", "run_metadata", "logs"):
        if plan.get(f"value_in_{surface}"):
            findings.append(f"proxy credential value present in {surface}")
    if plan.get("materialize_mode") != 0o600:
        findings.append("materialized proxy env must be mode 0600")
    if not plan.get("materialize_inside_job"):
        findings.append("proxy env must be materialized inside the job, not shipped in")
    if not plan.get("missing_enrollment_fails_by_name"):
        findings.append("missing enrollment must fail loudly naming the secret")
    if not plan.get("https_proxy_set"):
        findings.append("HTTPS_PROXY must be set for the CONNECT helper")
    if plan.get("credential_in_argv"):
        findings.append("credential must come from runtime env, never argv")
    if not plan.get("cleanup_after_job"):
        findings.append("materialized proxy env must be cleaned up after the job")
    if plan.get("log_masks_value") is not True:
        findings.append("value must be masked in logs")
    return findings


def _self_check() -> None:
    good = {
        "secret_name": SECRET_NAME,
        "materialize_mode": 0o600,
        "materialize_inside_job": True,
        "missing_enrollment_fails_by_name": True,
        "https_proxy_set": True,
        "cleanup_after_job": True,
        "log_masks_value": True,
    }
    assert check_plan(good) == [], check_plan(good)
    print("t3_proxy_provisioning_guard self-check ok")


if __name__ == "__main__":
    _self_check()
