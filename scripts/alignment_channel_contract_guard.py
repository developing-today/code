#!/usr/bin/env python3
"""Guard for the #alignment channel contract (code#2170).

One shared channel is the default topology (O(1) channels, one record);
point-to-point needs a stated high-volume or private-content reason.
Every dispatch carries ID/owner/scope/evidence from a verified sender,
is ACK/BLOCKED then RESULT in its own thread, dedupes by dispatch ID,
and never carries credentials. A roster member whose bot binding and
delivery are unverified must not be relied on for dispatch.
"""

from __future__ import annotations

REQUIRED_DISPATCH_FIELDS = ("dispatch_id", "owner", "scope", "evidence")


def evaluate(record: dict) -> list[str]:
    findings: list[str] = []
    topology = record.get("topology")
    if topology not in ("shared", "point_to_point"):
        findings.append("topology not decided (shared vs point_to_point)")
    elif topology == "point_to_point" and not record.get("pairwise_justification"):
        findings.append(
            "point-to-point without high-volume/private-content justification"
        )
    members = record.get("members") or []
    if not members:
        findings.append("channel roster not recorded")
    for member in members:
        if member.get("relied_on") and not member.get("binding_verified"):
            findings.append(
                f"member {member.get('name', '?')} relied on with unverified bot binding/delivery"
            )
    seen_ids: set = set()
    for dispatch in record.get("dispatches") or []:
        for field in REQUIRED_DISPATCH_FIELDS:
            if not dispatch.get(field):
                findings.append(f"dispatch missing {field}")
        did = dispatch.get("dispatch_id")
        if did in seen_ids:
            findings.append(f"duplicate dispatch_id {did} not deduped")
        seen_ids.add(did)
        if not dispatch.get("sender_verified"):
            findings.append(f"dispatch {did} from unverified sender")
        if dispatch.get("contains_credentials"):
            findings.append(f"dispatch {did} carries credentials")
        states = dispatch.get("states") or []
        if states and states[0] not in ("ACK", "BLOCKED"):
            findings.append(f"dispatch {did} does not start ACK/BLOCKED")
        if "RESULT" in states and not dispatch.get("result_in_thread"):
            findings.append(f"dispatch {did} RESULT not in its thread")
        if dispatch.get("claimed_complete") and "RESULT" not in states:
            findings.append(f"dispatch {did} claimed complete without RESULT")
    return findings


def _self_check() -> None:
    good = {
        "topology": "shared",
        "members": [{"name": "aster", "relied_on": True, "binding_verified": True}],
        "dispatches": [
            {
                "dispatch_id": "d1",
                "owner": "aster",
                "scope": "x",
                "evidence": "link",
                "sender_verified": True,
                "states": ["ACK", "RESULT"],
                "result_in_thread": True,
                "claimed_complete": True,
            }
        ],
    }
    assert evaluate(good) == []
    assert evaluate({}) != []
    print("alignment_channel_contract_guard self-check OK")


if __name__ == "__main__":
    _self_check()
