#!/usr/bin/env python3
"""Server-switch rollback-outcome guard for the web shell (#26243).

Planning, executor, and wiring guards landed earlier; this core judges
the outcome. A failed or rolled-back switch must leave the user on the
prior server with the same session, identity, and every draft; a
successful switch must actually move, keep identity and drafts, and a
failure that completed reconnect/reload steps without a rollback step
is a partial migration, named as such. Pure stdlib.
"""

from __future__ import annotations

_MUTATING_STEPS = {"reconnect", "asset-reload", "session-migrate"}


def check_switch_outcome(before, after, outcome):
    """before/after: {server, session_id, identity, drafts}.
    outcome: {status, steps, error?}. Returns sorted findings."""
    findings = []
    status = outcome.get("status")
    if status not in ("success", "failed", "rolled-back"):
        return [f"unknown-status:{status}"]
    lost = sorted(set(before.get("drafts", [])) - set(after.get("drafts", [])))
    if status == "success":
        if after.get("server") == before.get("server"):
            findings.append("success-same-server")
        if after.get("identity") != before.get("identity"):
            findings.append("identity-changed-on-success")
        for draft in lost:
            findings.append(f"success-lost-draft:{draft}")
        return sorted(findings)
    # failed / rolled-back: the prior state must be intact.
    if not outcome.get("error"):
        findings.append("missing-error-on-failure")
    if after.get("server") != before.get("server"):
        findings.append(f"{status}-changed-server")
    if after.get("session_id") != before.get("session_id"):
        findings.append(f"{status}-changed-session")
    if after.get("identity") != before.get("identity"):
        findings.append(f"{status}-changed-identity")
    for draft in lost:
        findings.append(f"{status}-lost-draft:{draft}")
    steps = outcome.get("steps", [])
    if _MUTATING_STEPS & set(steps) and "rollback" not in steps:
        findings.append("partial-migration-no-rollback")
    return sorted(findings)


def _self_check():
    before = {"server": "a", "session_id": "s1", "identity": "drewry", "drafts": ["d1"]}
    ok = dict(before, server="b", session_id="s2")
    assert (
        check_switch_outcome(before, ok, {"status": "success", "steps": ["reconnect"]})
        == []
    )
    assert "failed-lost-draft:d1" in check_switch_outcome(
        before,
        dict(before, drafts=[]),
        {"status": "failed", "steps": ["rollback"], "error": "down"},
    )
    assert "partial-migration-no-rollback" in check_switch_outcome(
        before, before, {"status": "failed", "steps": ["reconnect"], "error": "down"}
    )
    print("server_switch_rollback_guard self-check ok")


if __name__ == "__main__":
    _self_check()
