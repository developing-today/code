#!/usr/bin/env python3
"""Guard for #26243: session handoff when switching servers.

After a switch the session token must never be presented to the old
origin, in-flight requests must be drained or named as aborted (never
silently dropped), a switch attempted while offline must queue rather
than vanish, and the destination origin must be on the allowlist.
Probe/rollback/wiring angles live in their own guards.
"""
import sys


def validate(record):
    findings = []
    old = record.get("old_origin")
    new = record.get("new_origin")
    if not old or not new:
        findings.append("switch record missing old or new origin")
    elif old == new:
        findings.append("switch destination equals the current origin")
    if new and new not in (record.get("allowed_origins") or []):
        findings.append("destination origin is not on the allowlist")
    for req in record.get("requests_after_switch") or []:
        if req.get("origin") == old and req.get("carries_session_token"):
            findings.append("session token presented to the old origin "
                            "after the switch")
            break
    inflight = record.get("inflight_at_switch") or 0
    drained = record.get("inflight_drained") or 0
    aborted = record.get("inflight_aborted_named") or 0
    if drained + aborted < inflight:
        findings.append("in-flight requests neither drained nor named "
                        "as aborted")
    if record.get("offline_at_switch") and \
            record.get("offline_disposition") != "queued":
        findings.append("offline switch was not queued")
    if record.get("token_rotated_on_switch") is not True:
        findings.append("session token not rotated on switch")
    return findings


def _good():
    return {
        "old_origin": "https://a.example",
        "new_origin": "https://b.example",
        "allowed_origins": ["https://a.example", "https://b.example"],
        "requests_after_switch": [
            {"origin": "https://b.example", "carries_session_token": True}],
        "inflight_at_switch": 3,
        "inflight_drained": 2,
        "inflight_aborted_named": 1,
        "offline_at_switch": False,
        "offline_disposition": None,
        "token_rotated_on_switch": True,
    }


def main():
    assert validate(_good()) == []
    bad = _good()
    bad["requests_after_switch"].append(
        {"origin": "https://a.example", "carries_session_token": True})
    assert validate(bad), "token to old origin must be flagged"
    print("server_switch_session_handoff_guard self-check OK")
    return 0


if __name__ == "__main__":
    sys.exit(main())
