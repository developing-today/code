#!/usr/bin/env python3
"""Guard for scoping tailnet access to amd-6:443 opencode (code#1377).

Only the muse sandbox device and Drew's own devices may reach the opencode
serve endpoint; enrolled codex-environment nodes may not. Narrowing must
not break other amd-6 consumers (e.g. the aggregator route on :4870).
"""

from __future__ import annotations

ALLOWED_CLASSES = {"muse-sandbox", "drew-devices"}
ENDPOINT = "amd-6:443"


def evaluate(record: dict) -> list[str]:
    findings: list[str] = []
    grants = record.get("grants") or []
    for grant in grants:
        if grant.get("dst") == ENDPOINT:
            extra = set(grant.get("src_classes") or []) - ALLOWED_CLASSES
            if extra:
                findings.append(
                    f"{ENDPOINT} reachable by extra classes: {sorted(extra)}"
                )
    if not any(g.get("dst") == ENDPOINT for g in grants):
        findings.append(f"no grant names {ENDPOINT} explicitly")
    if record.get("codex_env_nodes_can_connect"):
        findings.append("codex-environment nodes can still connect")
    if not record.get("password_auth_enforced"):
        findings.append("opencode password auth no longer enforced")
    if record.get("sandbox_status") != 200:
        findings.append("sandbox no longer reaches serve route with auth")
    if not record.get("nonauthorized_refused"):
        findings.append("non-authorized device class not proven refused")
    if not record.get("other_consumers_checked"):
        findings.append("other amd-6 consumers not checked before narrowing")
    if record.get("aggregator_4870_ok") is not True:
        findings.append("aggregator route amd-6:4870 not verified working")
    if not record.get("change_and_test_commented"):
        findings.append("change + test result not commented on the issue")
    return findings


def _self_check() -> None:
    good = {
        "grants": [{"dst": ENDPOINT, "src_classes": sorted(ALLOWED_CLASSES)}],
        "codex_env_nodes_can_connect": False,
        "password_auth_enforced": True,
        "sandbox_status": 200,
        "nonauthorized_refused": True,
        "other_consumers_checked": True,
        "aggregator_4870_ok": True,
        "change_and_test_commented": True,
    }
    assert evaluate(good) == []
    assert evaluate({}) != []
    print("tailnet_opencode_policy_guard self-check OK")


if __name__ == "__main__":
    _self_check()
