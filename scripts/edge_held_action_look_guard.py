#!/usr/bin/env python3
"""Guard for pm-console edge held-action look-before-waiting (code#14102).

An action the host may have done must not wait a day when the edge can see
for itself whether it happened. Observable kinds are looked up; kinds the
edge cannot tell apart from a deliberate repeat are left alone.
"""

from __future__ import annotations

OBSERVABLE_KINDS = {"owner-comment", "rank-set"}
# "Long enough" must exceed what one asking of the host can take (ACT_MS)
# by a margin, so the host cannot still be in the middle of the action.
MIN_THRESHOLD_MULTIPLE = 4


def decide(record: dict) -> str:
    """Return settle-done | edge-do | hand-to-host | leave-held."""
    if record.get("host_reported"):
        return "hand-to-host"
    if record.get("kind") not in OBSERVABLE_KINDS:
        return "leave-held"
    if record.get("observed_done"):
        return "settle-done"
    act_ms = record.get("act_ms") or 0
    threshold = record.get("threshold_ms") or 0
    if act_ms and threshold >= MIN_THRESHOLD_MULTIPLE * act_ms:
        if (record.get("elapsed_ms") or 0) >= threshold:
            return "edge-do"
    return "leave-held"


def evaluate(record: dict) -> list[str]:
    findings: list[str] = []
    if record.get("kind") in OBSERVABLE_KINDS and not record.get("looked"):
        findings.append("observable held action was never looked up")
    if record.get("kind") not in OBSERVABLE_KINDS and record.get("edge_did"):
        findings.append("unobservable kind must be left alone, edge did it")
    if record.get("observed_done") and record.get("handed_to_host"):
        findings.append("settled-done hold was still handed to the host")
    act_ms = record.get("act_ms") or 0
    threshold = record.get("threshold_ms") or 0
    if act_ms and threshold and threshold < MIN_THRESHOLD_MULTIPLE * act_ms:
        findings.append("threshold shorter than host-asking bound (ACT_MS)")
    if threshold and not record.get("threshold_reason"):
        findings.append("threshold chosen without a written reason")
    if record.get("edge_did") and not record.get("observed_done"):
        if decide(record) != "edge-do":
            findings.append("edge acted before host could be ruled out")
    return findings


def _self_check() -> None:
    base = {
        "kind": "owner-comment",
        "looked": True,
        "act_ms": 5000,
        "threshold_ms": 30000,
        "threshold_reason": "6x ACT_MS",
        "elapsed_ms": 60000,
    }
    assert decide({**base, "observed_done": True}) == "settle-done"
    assert decide(base) == "edge-do"
    assert decide({**base, "kind": "opaque"}) == "leave-held"
    assert evaluate(base) == []
    print("edge_held_action_look_guard self-check OK")


if __name__ == "__main__":
    _self_check()
