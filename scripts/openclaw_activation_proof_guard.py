#!/usr/bin/env python3
"""OpenClaw post-fix activation proof guard (#6167).

Activation is proven only by the full post-restart proof set, each
item evidenced after the restart that applied the merged fixes:
gateway health + Slack connected, ltm stats > 0 after a real
conversation, a memory_recall hit from an agent turn, >=3
wake-triggered heartbeat runs, and the version string read from the
new unit's store path. Stale (pre-restart) evidence never counts.
"""

import sys

REQUIRED = (
    "gateway_health",
    "slack_connected",
    "ltm_after_conversation",
    "memory_recall_hit",
    "heartbeat_runs",
    "version_from_store_path",
)


def check(record):
    findings = []
    restart = record.get("restart_at")
    if restart is None:
        findings.append("no gateway restart recorded; merged fixes not applied")
    proofs = record.get("proofs") or {}
    for name in REQUIRED:
        p = proofs.get(name)
        if not p:
            findings.append(f"missing proof: {name}")
            continue
        if restart is not None and p.get("at", 0) <= restart:
            findings.append(f"stale proof (pre-restart): {name}")
        if name == "heartbeat_runs" and p.get("count", 0) < 3:
            findings.append("fewer than 3 wake-triggered heartbeat runs")
        if name == "ltm_after_conversation" and p.get("count", 0) <= 0:
            findings.append("ltm stats not > 0 after a real conversation")
        if name == "version_from_store_path" and not str(p.get("value", "")).startswith(
            "/nix/store/"
        ):
            findings.append("version not read from the new unit store path")
    if record.get("gateway_death_alerting") is not True:
        findings.append("gateway-death alerting not armed")
    return findings


def _self_check():
    good = {
        "restart_at": 100,
        "gateway_death_alerting": True,
        "proofs": {n: {"at": 200} for n in REQUIRED},
    }
    good["proofs"]["heartbeat_runs"] = {"at": 200, "count": 3}
    good["proofs"]["ltm_after_conversation"] = {"at": 200, "count": 2}
    good["proofs"]["version_from_store_path"] = {
        "at": 200,
        "value": "/nix/store/x-openclaw/bin/openclaw",
    }
    assert check(good) == [], check(good)
    assert check({}) != []
    print("openclaw_activation_proof_guard self-check ok")


if __name__ == "__main__":
    _self_check()
    sys.exit(0)
