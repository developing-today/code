#!/usr/bin/env python3
"""Guard: laptop keyring unlock after daemon restart (#10724).

When the keyring daemon restarts locked, Secret Service consumers block
silently. This guard requires an unlock attempt after restart, bounds
locked duration, and names blocked consumers.
"""

import sys

MAX_LOCKED_S = 600


def evaluate(record):
    findings = []
    if record.get("daemon_restarted") and not record.get("unlock_attempted"):
        findings.append("keyring daemon restarted with no unlock attempt")
    locked = record.get("locked_duration_s")
    if record.get("locked"):
        if locked is None:
            findings.append("keyring locked with unknown duration")
        elif locked > MAX_LOCKED_S:
            findings.append(f"keyring locked {locked}s > {MAX_LOCKED_S}s")
    blocked = record.get("blocked_consumers") or []
    if blocked and not record.get("blocked_named_in_alert"):
        findings.append(f"blocked Secret Service consumers not named: {blocked}")
    if record.get("unlock_source") == "plaintext_file":
        findings.append("keyring unlock secret sourced from plaintext file")
    if record.get("locked") and record.get("consumers_reported_healthy"):
        findings.append("consumers reported healthy while keyring locked")
    return findings


def _self_check():
    assert (
        evaluate({"daemon_restarted": True, "unlock_attempted": True, "locked": False})
        == []
    )
    assert evaluate({"daemon_restarted": True}) != []
    print("keyring_session_unlock_guard self-check OK")


if __name__ == "__main__":
    _self_check()
    sys.exit(0)
