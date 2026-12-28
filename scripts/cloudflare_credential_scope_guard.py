#!/usr/bin/env python3
"""Cloudflare credential architecture guard (developing-today/code#8820).

Purpose-scoped Cloudflare credentials, never one broad key: account
admin token stored but never in Worker secrets/env; day-to-day,
bucket-scoped R2, and inference-only tokens each least-privilege;
on-disk secrets backed up to Bitwarden with round-trip verification.
"""


def evaluate(plan):
    findings = []
    if plan.get("admin_token_in_worker_secrets_or_env"):
        findings.append("admin token must never be placed in Worker secrets/env")
    if not plan.get("day_to_day_token_scoped"):
        findings.append(
            "day-to-day token scoped to Workers/KV/R2/D1/Queues + Tail read"
        )
    if not plan.get("r2_token_bucket_scoped"):
        findings.append("R2 token must be bucket-scoped")
    if not plan.get("inference_token_inference_only"):
        findings.append("inference token must be inference-only")
    if plan.get("single_broad_key_in_use"):
        findings.append("no single broad key in day-to-day use")
    if not plan.get("tokens_live_tested_at_mint"):
        findings.append("each token live-tested when minted")
    if not plan.get("ondisk_secrets_backed_up_bitwarden"):
        findings.append("on-disk secrets backed up into Bitwarden")
    if not plan.get("backup_round_trip_verified"):
        findings.append("backup round-trip (sha256) verified")
    return findings


GOOD_PLAN = {
    "admin_token_in_worker_secrets_or_env": False,
    "day_to_day_token_scoped": True,
    "r2_token_bucket_scoped": True,
    "inference_token_inference_only": True,
    "single_broad_key_in_use": False,
    "tokens_live_tested_at_mint": True,
    "ondisk_secrets_backed_up_bitwarden": True,
    "backup_round_trip_verified": True,
}


def main():
    findings = evaluate(GOOD_PLAN)
    assert not findings, findings
    print("cloudflare_credential_scope_guard self-check PASS")


if __name__ == "__main__":
    main()
