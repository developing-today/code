#!/usr/bin/env python3
"""Guard for push-registry Turso -> D1 move (#15561, CF-5e).

Order is load-bearing: enumerate tables, create matching D1 schema, copy
+ hash-verify, record rollback BEFORE flip, refresh at flip, verify live,
retire Turso only after D1 verified live.
"""

from __future__ import annotations

STAGES = [
    "enumerated",
    "schema_created",
    "copied",
    "hash_verified",
    "rollback_recorded",
    "refreshed_at_flip",
    "flipped",
    "verified_live",
    "turso_retired",
]


def check_move(state: dict) -> list[str]:
    findings: list[str] = []
    done = state.get("done") or []
    for s in done:
        if s not in STAGES:
            findings.append(f"unknown stage: {s}")
    # Stages must complete in order, no skipping ahead.
    idx = [STAGES.index(s) for s in done if s in STAGES]
    if idx != sorted(idx) or idx != list(range(len(idx))):
        findings.append("stages out of order or skipped")
    tables = state.get("tables") or []
    if "enumerated" in done and "push_endpoints" not in tables:
        findings.append("enumeration must include push_endpoints")
    if "copied" in done and not state.get("counts_match"):
        findings.append("copy without matching row counts")
    if "hash_verified" in done and not state.get("hashes_match"):
        findings.append("hash verification claimed but hashes differ")
    if "flipped" in done and "rollback_recorded" not in done:
        findings.append("flip before rollback note recorded")
    if "flipped" in done and "refreshed_at_flip" not in done:
        findings.append("flip without final refresh (Turso writes drift D1)")
    if "turso_retired" in done and "verified_live" not in done:
        findings.append("Turso retired before D1 verified live")
    if "verified_live" in done and not (
        state.get("live_lookup_ok") and state.get("live_test_send_ok")
    ):
        findings.append("live verification needs registration lookup + test send")
    if state.get("flip_is_config_change") is False:
        findings.append("flip must be a config change with recorded rollback")
    return findings


def _self_check() -> None:
    good = {
        "done": STAGES[:5],
        "tables": ["push_endpoints"],
        "counts_match": True,
        "hashes_match": True,
        "flip_is_config_change": True,
    }
    assert check_move(good) == [], check_move(good)
    print("push_registry_d1_move_guard self-check ok")


if __name__ == "__main__":
    _self_check()
